//! Native controls for the shared executable/decoder model.

use hiewbie_core::FileLayoutSnapshot;
use hiewbie_core::formats::{
    BinaryFormat, DosHeader, DosStub, Endian, Executable, FileRange, NeHeader, NeSelfLoader,
    NetWareHeader, PeSymbolRows, StructureKind, StructureRecord, StructureRef,
};
use hiewbie_core::instructions::{
    ArmRevision, ContributedName, CpuProfile, DecodeMode, MAX_DECODER_CONFIG_BYTES,
};
use hiewbie_core::symbols::{PeImportKind, SymbolKind, SymbolTarget};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::decoder_chooser::{self, Setting};
use super::field::{Field, History, TextField};
use super::file_prompt::{FilePrompt, Purpose};
use super::list_scroll::ListScroll;
use crate::extension_run::read_argument_file;
use crate::settings::cursor::CaretMode;

/// HIEW 8.63's Decode state behind Shift+F1 and Ctrl+F1: an instruction set,
/// x86 or ARM, and a width that is automatic or chosen. Shift+F1 switches
/// the set and keeps the width; Ctrl+F1 visits each width of the set once
/// and then returns to the automatic width.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct DecoderCycle {
    /// The explicit decoder this state selected. Another selection, such as
    /// one from Ctrl+A, ends the state.
    applied: Option<DecodeMode>,
    arm: bool,
    /// The chosen width in bits; `None` keeps the automatic width.
    width: Option<u8>,
    /// Ctrl+F1 presses since the width was automatic or Shift+F1 switched.
    steps: u8,
    /// The title label while the state applies, such as `a32` or `16`.
    label: Option<&'static str>,
}

/// The widths in the order Ctrl+F1 visits them.
const WIDTHS: [u8; 3] = [16, 32, 64];

impl DecoderCycle {
    /// The instruction set and chosen width of a decoder that no Shift+F1 or
    /// Ctrl+F1 selected.
    fn from_mode(mode: DecodeMode, explicit: bool) -> Option<Self> {
        let (arm, width) = match mode {
            DecodeMode::X86_16 => (false, 16),
            DecodeMode::X86_32 => (false, 32),
            DecodeMode::X86_64 => (false, 64),
            DecodeMode::Thumb => (true, 16),
            DecodeMode::Arm => (true, 32),
            DecodeMode::Aarch64 => (true, 64),
            DecodeMode::Contributed(_) => return None,
        };
        Some(Self {
            applied: None,
            arm,
            width: explicit.then_some(width),
            steps: 0,
            label: None,
        })
    }

    /// The width that the automatic decoder implies: 32 for 32-bit ARM and
    /// Thumb images, 64 for AArch64.
    fn automatic_width(mode: Option<DecodeMode>) -> u8 {
        match mode {
            Some(DecodeMode::X86_16) => 16,
            Some(DecodeMode::X86_64 | DecodeMode::Aarch64) => 64,
            _ => 32,
        }
    }

    fn supported(arm: bool, width: u8) -> bool {
        !arm || width != 64
    }

    /// The next Ctrl+F1 state.
    fn step(self, automatic: u8) -> Self {
        let count = WIDTHS
            .iter()
            .filter(|&&width| Self::supported(self.arm, width))
            .count();
        if usize::from(self.steps) >= count {
            return Self {
                width: None,
                steps: 0,
                ..self
            };
        }
        let current = self.width.unwrap_or(automatic);
        let at = WIDTHS
            .iter()
            .position(|&width| width == current)
            .unwrap_or(1);
        let next = (1..=WIDTHS.len())
            .map(|offset| WIDTHS[(at + offset) % WIDTHS.len()])
            .find(|&width| Self::supported(self.arm, width))
            .unwrap_or(current);
        Self {
            width: Some(next),
            steps: self.steps.saturating_add(1),
            ..self
        }
    }

    /// The Shift+F1 state: the other set at the same width. ARM has no
    /// chosen 64-bit width, so HIEW shows a chosen 64 as ARM at 32.
    fn switch(self) -> Self {
        let arm = !self.arm;
        Self {
            arm,
            width: match self.width {
                Some(64) if arm => Some(32),
                width => width,
            },
            steps: 0,
            ..self
        }
    }

    /// The explicit decoder and the title label of this state, or `None`
    /// for automatic inference.
    fn decoder(
        self,
        automatic: Option<DecodeMode>,
        width: u8,
    ) -> (Option<DecodeMode>, Option<&'static str>) {
        let automatic_arm = matches!(
            automatic,
            Some(DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Aarch64)
        );
        let automatic_x86 = automatic.is_some_and(DecodeMode::is_x86);
        let mode = |bits: u8| match (self.arm, bits) {
            (false, 16) => DecodeMode::X86_16,
            (false, 64) => DecodeMode::X86_64,
            (false, _) => DecodeMode::X86_32,
            (true, 32) => DecodeMode::Arm,
            // HIEW has no 64-bit ARM decoder and shows Thumb.
            (true, _) => DecodeMode::Thumb,
        };
        match self.width {
            None if (self.arm && automatic_arm) || (!self.arm && automatic_x86) => (None, None),
            None => (
                Some(mode(width)),
                Some(match width {
                    16 => "a16",
                    64 => "a64",
                    _ => "a32",
                }),
            ),
            Some(bits) => (
                Some(mode(bits)),
                Some(match bits {
                    16 => "16",
                    64 => "64",
                    _ => "32",
                }),
            ),
        }
    }
}
use super::modal_keys::{self, Bar, Binding};
use super::symbol_info::SymbolInfo;
use super::symbols::PeImportPicker;
use super::wildcard_filter::{FilterInput, ResourceMask};
use super::{
    AnalysisPreparation, ByteSource, Command, Dialog, Effect, FileOffset, HeaderFieldPrompt, Help,
    HelpTopic, InputDialog, KeyCode, KeyEvent, KeyModifiers, PromptKind, Ui, UiAction, ViewMode,
    escaped_text, is_control_char,
};
use super::{
    header_cells, legacy_exports, linear_header, ne_header, netware_header, pe_exceptions,
    pe_exports, pe_header, pe_imports, pe_raw_imports, pe_resources, portable_header,
    render::{PANEL, dialog_surface, render_legacy_name_list, two_title_dialog},
    symbol_table_filter, te_header,
};

#[path = "pe_directories.rs"]
mod pe_directories;
#[path = "pe_edit.rs"]
mod pe_edit;

const PROFILES: [Option<DecodeMode>; 7] = [
    None,
    Some(DecodeMode::X86_16),
    Some(DecodeMode::X86_32),
    Some(DecodeMode::X86_64),
    Some(DecodeMode::Arm),
    Some(DecodeMode::Thumb),
    Some(DecodeMode::Aarch64),
];

impl<S: ByteSource> Ui<S> {
    /// Change one decoder chooser setting; the base opens its own prompt.
    fn change_decoder_setting(&mut self, dialog: &AnalysisDialog, setting: Setting) {
        match setting {
            Setting::Endian => {
                let (endian, message) = match self.editor.endian_override() {
                    None => (Some(Endian::Little), "Explicit little-endian decoding"),
                    Some(Endian::Little) => (
                        Some(Endian::Big),
                        "Big-endian selected; unsupported decoding remains explicit",
                    ),
                    Some(Endian::Big) => {
                        (None, "Byte order follows the parsed image or raw default")
                    }
                };
                self.analysis_dispatch(Command::SetEndian(endian), message);
            }
            Setting::Raw => {
                let raw = !self.editor.decode_context().raw;
                self.analysis_dispatch(
                    Command::SetRaw(raw),
                    "Raw addressing toggled; decoder selection is independent",
                );
            }
            Setting::Base => {}
            Setting::ArmRevision => {
                let selected = self.editor.arm_revision_override();
                let next = selected.map_or(0, |revision| revision as usize + 1);
                let revision = ArmRevision::ALL.get(next).copied();
                self.analysis_dispatch(Command::SetArmRevision(revision), "ARM version updated");
            }
            Setting::Cpu => {
                // The stops follow the selected row, or the code at the cursor.
                let selected = self
                    .decode_profiles()
                    .get(dialog.selected)
                    .copied()
                    .flatten();
                let mode = selected.or_else(|| {
                    self.editor
                        .code_rows(1)
                        .ok()
                        .and_then(|rows| rows.first().and_then(|row| row.mode))
                });
                let current = self.editor.cpu_profile_override();
                let profile = match mode {
                    Some(DecodeMode::Contributed(name)) => self
                        .editor
                        .contributed_architectures()
                        .iter()
                        .find(|architecture| architecture.name == name)
                        .and_then(|architecture| architecture.next_profile(current)),
                    _ => CpuProfile::next_for(current, mode),
                };
                if profile == current {
                    self.notice("This decoder has no CPU profile to choose");
                } else {
                    self.analysis_dispatch(Command::SetCpuProfile(profile), "CPU profile updated");
                }
            }
        }
    }

    /// The decoder chooser's row name: HIEW's spelling for a built-in
    /// decoder, the id for an extension's.
    fn decoder_label(mode: Option<DecodeMode>) -> String {
        match mode {
            None => "Auto".to_owned(),
            Some(DecodeMode::Arm) => "ARM".to_owned(),
            Some(DecodeMode::Thumb) => "Thumb".to_owned(),
            Some(DecodeMode::Aarch64) => "AArch64".to_owned(),
            Some(mode) => escaped_text(&mode.to_string()),
        }
    }

    /// The decoder of Code for the header windows (UX register DEC-02): the
    /// plugin's own name, a built-in decoder, or `Unavailable` when no loaded
    /// decoder reads the file.
    fn header_decoder(&self) -> String {
        let selected = self
            .editor
            .decode_mode_override()
            .or_else(|| self.editor.automatic_decode_mode());
        match selected {
            Some(DecodeMode::Contributed(_)) if self.contributed_title(selected).is_some() => {
                Self::decoder_label(selected)
            }
            Some(DecodeMode::Contributed(_)) | None => "Unavailable".to_owned(),
            Some(_) => format!("{} (built-in)", Self::decoder_label(selected)),
        }
    }

    /// The extension's name for a decoder it contributes.
    fn contributed_title(&self, mode: Option<DecodeMode>) -> Option<&str> {
        let Some(DecodeMode::Contributed(name)) = mode else {
            return None;
        };
        self.editor
            .contributed_architectures()
            .iter()
            .find(|architecture| architecture.name == name)
            .map(|architecture| architecture.title.as_str())
    }

    /// What the plugin calls the file that this decoder needs.
    fn decoder_file_label(&self, name: ContributedName) -> Option<&str> {
        self.editor
            .contributed_architectures()
            .iter()
            .find(|architecture| architecture.name == name)?
            .config
            .as_deref()
    }

    /// The decoder of the selected row, or on Auto the one in use, when it
    /// decodes with a file of the user.
    fn configurable(&self, dialog: &AnalysisDialog) -> Option<ContributedName> {
        let selected = self.decode_profiles().get(dialog.selected).copied()?;
        match selected.or_else(|| self.editor.decode_mode_override())? {
            DecodeMode::Contributed(name) if self.decoder_file_label(name).is_some() => Some(name),
            _ => None,
        }
    }

    /// The decoder of `mode`, when it still needs its file.
    fn unconfigured(&self, mode: Option<DecodeMode>) -> Option<ContributedName> {
        match mode? {
            DecodeMode::Contributed(name)
                if self.decoder_file_label(name).is_some()
                    && self.editor.decoder_setup(name).is_none() =>
            {
                Some(name)
            }
            _ => None,
        }
    }

    /// Ask for the file of a decoder over the chooser.
    fn open_decoder_file(&mut self, decoder: ContributedName, origin: AnalysisDialog) {
        let label = self
            .decoder_file_label(decoder)
            .unwrap_or_default()
            .to_owned();
        let previous = self
            .decoder_files
            .iter()
            .find_map(|(known, path)| (*known == decoder).then_some(path.as_str()));
        let purpose = Purpose::Decoder {
            decoder,
            label,
            origin: Box::new(origin),
        };
        let folder = std::env::current_dir().ok();
        self.dialog = Some(Dialog::FileName(Box::new(FilePrompt::for_decoder(
            purpose, previous, folder,
        ))));
    }

    /// Give the decoder the file in the window and show Decode. A file that
    /// it does not take leaves the window open with the reason.
    pub(super) fn configure_decoder(
        &mut self,
        decoder: ContributedName,
        mut prompt: Box<FilePrompt>,
    ) {
        let path = prompt.name();
        let configured = read_argument_file(&path, MAX_DECODER_CONFIG_BYTES).and_then(|file| {
            self.editor
                .configure_decoder(decoder, &file)
                .map_err(|error| error.to_string())
        });
        if let Err(reason) = configured {
            prompt.refuse(&reason);
            self.dialog = Some(Dialog::FileName(prompt));
            return;
        }
        self.decoder_files.retain(|(known, _)| *known != decoder);
        self.decoder_files.push((decoder, path));
        self.analysis_dispatch(
            Command::SetMode(ViewMode::Code),
            "Decoder selection applied",
        );
    }

    /// Help's list of the engine behind each decoder, one row per engine.
    fn decoder_engines(&self) -> Vec<String> {
        let mut engines: Vec<(String, Vec<String>)> = Vec::new();
        for mode in self.decode_profiles().into_iter().flatten() {
            let engine = match self.contributed_title(Some(mode)) {
                Some(title) => format!("{}, extension", escaped_text(title)),
                None => mode.backend().to_owned(),
            };
            let label = Self::decoder_label(Some(mode));
            match engines.iter_mut().find(|(name, _)| *name == engine) {
                Some((_, labels)) => labels.push(label),
                None => engines.push((engine, vec![label])),
            }
        }
        engines
            .into_iter()
            .map(|(engine, labels)| format!("{}: {engine}", labels.join(", ")))
            .collect()
    }

    fn render_decoder_chooser(&self, frame: &mut Frame<'_>, area: Rect, dialog: &AnalysisDialog) {
        let decoders: Vec<_> = self
            .decode_profiles()
            .into_iter()
            .map(|mode| decoder_chooser::Row {
                label: Self::decoder_label(mode),
                // Auto shows what it resolves to; an extension row its name.
                value: match mode {
                    None => self
                        .editor
                        .automatic_decode_mode()
                        .map_or_else(|| "none".to_owned(), |mode| Self::decoder_label(Some(mode))),
                    Some(_) => self
                        .contributed_title(mode)
                        .map(escaped_text)
                        .unwrap_or_default(),
                },
            })
            .collect();
        let context = self.editor.decode_context();
        let setting = |label: &str, value: String| decoder_chooser::Row {
            label: label.to_owned(),
            value,
        };
        // A decoder with a file shows what the file describes.
        let configured =
            self.configurable(dialog)
                .map(|name| match self.editor.decoder_setup(name) {
                    Some((setup, _)) => escaped_text(&setup.title),
                    None => "needs a file".to_owned(),
                });
        let cpu = match self.editor.cpu_profile_override() {
            _ if configured.is_some() => configured.unwrap_or_default(),
            // The profile that the file's header selects.
            None => {
                let profile = match context.mode {
                    Some(DecodeMode::Contributed(name)) => self.editor.header_profile(name),
                    _ => None,
                };
                match profile {
                    Some(profile) if context.cpu == Some(CpuProfile::Contributed(profile.name)) => {
                        format!("auto, {}", escaped_text(&profile.title))
                    }
                    _ => "off".to_owned(),
                }
            }
            // An extension's profile shows its name.
            Some(CpuProfile::Contributed(name)) => self
                .editor
                .contributed_architectures()
                .iter()
                .flat_map(|architecture| &architecture.profiles)
                .find(|profile| profile.name == name)
                .map_or_else(|| name.to_string(), |profile| escaped_text(&profile.title)),
            Some(cpu) => cpu.to_string(),
        };
        let settings = [
            setting(
                "Endian",
                match self.editor.endian_override() {
                    None => format!("auto, {}", context.endian),
                    Some(endian) => endian.to_string(),
                },
            ),
            setting("Raw", if context.raw { "on" } else { "off" }.to_owned()),
            setting(
                "Raw base",
                if context.raw {
                    format!("{:X}", context.base.get() / self.editor.address_unit())
                } else {
                    "image".to_owned()
                },
            ),
            setting(
                "ARM revision",
                self.editor
                    .arm_revision_override()
                    .map_or_else(|| "any".to_owned(), |revision| revision.to_string()),
            ),
            setting("CPU", cpu),
        ];
        decoder_chooser::render(frame, area, &decoders, dialog.selected, &settings);
    }

    /// The rows of the architecture list: the built-in decoders, then those
    /// of the loaded extensions.
    fn decode_profiles(&self) -> Vec<Option<DecodeMode>> {
        PROFILES
            .into_iter()
            .chain(
                self.editor
                    .contributed_architectures()
                    .iter()
                    .map(|architecture| Some(DecodeMode::Contributed(architecture.name))),
            )
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AnalysisPage {
    Overview,
    Regions,
    FileLayout,
    Fields,
    Structures,
    PeDirectories,
    PeResources,
    PeResourceStrings,
    /// Runtime functions or SafeSEH handlers (HDR-25).
    PeExceptions,
    /// The stored import tables (HDR-26).
    PeRawImports,
    NeSegments,
    NeFlags,
    NeModules,
    NeSelfLoader,
    DosStubHeader,
    NeExports,
    NetwareFlags,
    NetwareLibraries,
    LinearFlags,
    LinearObjects,
    LinearImports,
    LinearExports,
    Slices,
    Profiles,
    Symbols,
    Imports,
    Exports,
    /// HIEW ELF PrgTbl, SecTbl, and Librar.
    ElfPrograms,
    ElfSections,
    ElfLibraries,
    /// HIEW ELF and Mach-O SymTbl: every stored symbol table entry (#391).
    SymbolTable,
    /// HIEW Mach-O Flags, SecTbl, SegTbl, and LdCmd.
    MachOFlags,
    MachOSections,
    MachOSegments,
    LoadCommands,
    /// The flags of the selected Mach-O section or segment, over its table.
    MachOSectionFlags,
    MachOSegmentFlags,
    /// The flags of the selected TE section, over ObjTbl.
    TeSectionFlags,
}

impl AnalysisPage {
    pub(super) fn is_symbols(self) -> bool {
        matches!(self, Self::Symbols | Self::Imports | Self::Exports)
    }

    /// Pages whose rows come from the parsed symbol table.
    pub(super) fn needs_symbols(self) -> bool {
        self.is_symbols() || matches!(self, Self::ElfLibraries | Self::SymbolTable)
    }

    pub(super) fn is_structures(self) -> bool {
        matches!(
            self,
            Self::Structures
                | Self::PeDirectories
                | Self::PeResources
                | Self::PeResourceStrings
                | Self::PeExceptions
                | Self::NeSegments
                | Self::LinearObjects
                | Self::LoadCommands
        )
    }

    fn has_image_rows(self) -> bool {
        self.is_structures()
            || self.is_symbols()
            || matches!(
                self,
                Self::Fields
                    | Self::Regions
                    | Self::Slices
                    | Self::LinearImports
                    | Self::PeRawImports
                    | Self::ElfPrograms
                    | Self::ElfSections
                    | Self::ElfLibraries
                    | Self::SymbolTable
                    | Self::MachOSections
                    | Self::MachOSegments
                    | Self::LoadCommands
                    | Self::MachOSectionFlags
                    | Self::MachOSegmentFlags
                    | Self::TeSectionFlags
            )
    }

    /// The HIEW ELF and Mach-O header tables (#388).
    pub(super) fn is_portable_table(self) -> bool {
        matches!(
            self,
            Self::ElfPrograms
                | Self::ElfSections
                | Self::ElfLibraries
                | Self::SymbolTable
                | Self::MachOFlags
                | Self::MachOSections
                | Self::MachOSegments
                | Self::LoadCommands
                | Self::MachOSectionFlags
                | Self::MachOSegmentFlags
        )
    }

    /// The table that a Mach-O flag view returns to on Escape.
    fn flag_table(self) -> Option<Self> {
        match self {
            Self::MachOSectionFlags => Some(Self::MachOSections),
            Self::MachOSegmentFlags => Some(Self::MachOSegments),
            Self::TeSectionFlags => Some(Self::Regions),
            _ => None,
        }
    }

    pub(super) fn structure_rows(
        self,
        image: &Executable,
    ) -> impl Iterator<Item = (usize, &StructureRecord)> {
        image
            .records
            .iter()
            .enumerate()
            .filter(move |(index, row)| match self {
                Self::PeExceptions => image
                    .pe_exceptions()
                    .binary_search_by_key(index, |entry| entry.record_index)
                    .is_ok(),
                Self::PeDirectories => matches!(row.kind, StructureKind::PeDirectory { .. }),
                Self::PeResources => row.kind == StructureKind::ResourceData,
                Self::PeResourceStrings => {
                    matches!(row.kind, StructureKind::ResourceString { .. })
                        && !row.detail.is_empty()
                }
                Self::NeSegments | Self::LinearObjects => row.kind == StructureKind::Segment,
                Self::LoadCommands => row.kind == StructureKind::LoadCommand,
                _ => true,
            })
    }

    pub(super) fn symbol_kind(self) -> Option<SymbolKind> {
        match self {
            Self::Imports => Some(SymbolKind::Import),
            Self::Exports => Some(SymbolKind::Export),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum AnalysisAction {
    Help,
    Header,
    Entry,
    DosOverlay(usize),
    Page(AnalysisPage),
    Tls,
    Timestamp,
    PeDirectoryTarget,
    /// Follow the handler or the unwind record of an exception entry.
    PeExceptionLink(pe_exceptions::Link),
    PeImportPicker(PeImportKind),
    PeClearImportLibrary,
    PeRawImports,
    SymbolInfo,
    /// Go to the stored DLL or function name of a raw import row.
    PeRawImportName,
    SortPeImports(pe_imports::Sort),
    FilterPeImports(pe_imports::MaskField),
    ReferPeImport,
    ReferAnyPeImport,
    SortPeExports(pe_exports::Sort),
    FilterPeExports,
    UndecorateExports,
    FilterSymbolTable,
    ResourceFilter,
    SortPeResources(pe_resources::Sort),
    StorePeResource,
    SortLegacyExports(legacy_exports::Sort),
    FilterLegacyExports,
    EditField,
    /// Edit the fields of the selected ELF program or section header.
    EditTableRow,
    /// Select the section that the selected ELF section names in `sh_link` or `sh_info`.
    ElfSectionLink,
    ElfSectionInfo,
    /// Show the flags of the selected table row over the table.
    RowFlags(AnalysisPage),
    /// A PE summary or ObjTbl editing function.
    PeEdit(pe_edit::Action),
    /// Mark the selected file range as a block.
    MarkFileRange,
    /// Change a decoder chooser setting.
    Decoder(Setting),
    Follow(Command, &'static str),
    NoOp,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FieldScope {
    ElfProgram(usize),
    ElfSection(usize),
}

fn metadata_bindings(has_entry: bool) -> [Binding<AnalysisAction>; 7] {
    [
        ANALYSIS_HELP,
        Binding::new(4, "Fields", AnalysisAction::Page(AnalysisPage::Fields))
            .documented("Browse header fields and their backing bytes"),
        Binding::new(5, "Entry", AnalysisAction::Entry)
            .documented("Follow the checked file-backed entry point")
            .disabled_if(!has_entry, "This image declares no supported entry point"),
        Binding::new(6, "Region", AnalysisAction::Page(AnalysisPage::Regions))
            .documented("Browse sections and load regions"),
        Binding::new(7, "Import", AnalysisAction::Page(AnalysisPage::Imports))
            .documented("Browse parsed imports and coverage notes"),
        Binding::new(8, "Header", AnalysisAction::Page(AnalysisPage::Overview))
            .documented("Return to the executable overview"),
        Binding::new(9, "Export", AnalysisAction::Page(AnalysisPage::Exports))
            .documented("Browse parsed exports and coverage notes"),
    ]
}

/// The formats whose Fields page is HIEW's field list (UX register HDR-01).
fn uses_field_list(image: &Executable) -> bool {
    pe_header::is_pe(image)
        || te_header::is_te_or_object(image)
        || portable_header::is_elf(image)
        || portable_header::is_macho(image)
        || image.dos.is_some()
        || image.ne.is_some()
        || linear_header::is_linear(image)
        || image.netware.is_some()
}

/// Why a page that needs the checked image is gray over a tolerant reading
/// (UX register HDR-05).
const UNCHECKED_HEADER: &str = "The header failed its checks; the status row says why";

/// The keys over the header of a COFF object file, which HIEW 8.63 does not
/// recognize. They are where the ELF and TE headers have the same tables.
fn object_header_bindings(image: &Executable) -> [Binding<AnalysisAction>; 7] {
    use AnalysisAction::{Entry, Page, Timestamp};
    use AnalysisPage::{Fields, Imports, Regions, Symbols};
    let symbols = image
        .coff_object()
        .is_some_and(|object| object.has_symbols());
    let missing = "This file has no symbol table";
    [
        ANALYSIS_HELP,
        Binding::new(5, "Entry", Entry)
            .documented("Follow the checked file-backed entry point")
            .disabled_if(true, "An object file has no entry point"),
        Binding::new(6, "ObjTbl", Page(Regions)).documented("List the section headers"),
        Binding::new(7, "Import", Page(Imports))
            .documented("List the symbols that other files define")
            .disabled_if(!symbols, missing),
        Binding::new(8, "SymTbl", Page(Symbols))
            .documented("List the stored symbol table entries")
            .disabled_if(!symbols, missing),
        Binding::new(4, "Fields", Page(Fields))
            .modified(KeyModifiers::ALT)
            .documented("Browse header fields and their backing bytes"),
        Binding::new(9, "UTC", Timestamp)
            .modified(KeyModifiers::ALT)
            .documented("Toggle UTC timestamp display"),
    ]
}

/// HIEW 8.63 TE header keys. Hiewbie's own pages move to Alt and the free F9.
/// Over a tolerant reading (HDR-05) only the keys whose structures are stored
/// and valid stay active.
fn te_header_bindings(image: &Executable) -> [Binding<AnalysisAction>; 6] {
    use AnalysisAction::{Entry, Page};
    use AnalysisPage::{Exports, Fields, Imports, Regions};
    let inspection = image.inspection.as_deref();
    let entry = match inspection {
        Some(inspection) => inspection.entry_problem,
        None => image
            .entry
            .is_none()
            .then_some("This image declares no supported entry point"),
    };
    let checked = inspection.map(|_| UNCHECKED_HEADER);
    let table = (!te_header::has_section_table(image)).then_some("The section table is not stored");
    [
        ANALYSIS_HELP,
        gray(
            Binding::new(5, "Entry", Entry)
                .documented("Follow the checked file-backed entry point"),
            entry,
        ),
        gray(
            Binding::new(6, "ObjTbl", Page(Regions)).documented("List the section headers"),
            table,
        ),
        gray(
            Binding::new(9, "Export", Page(Exports))
                .documented("Browse parsed exports and coverage notes"),
            checked,
        ),
        gray(
            Binding::new(4, "Fields", Page(Fields))
                .modified(KeyModifiers::ALT)
                .documented("Browse header fields and their backing bytes"),
            checked,
        ),
        gray(
            Binding::new(7, "Import", Page(Imports))
                .modified(KeyModifiers::ALT)
                .documented("Browse parsed imports and coverage notes"),
            checked,
        ),
    ]
}

/// The file range table marks the selected range as a block on F2, as B
/// does.
const FILE_RANGE_BINDINGS: [Binding<AnalysisAction>; 2] = [
    ANALYSIS_HELP,
    Binding::new(2, "Block", AnalysisAction::MarkFileRange)
        .documented("Mark the selected file range as a block"),
];

/// The decoder chooser keys (HDR-04); the letters still work.
const DECODER_BINDINGS: [Binding<AnalysisAction>; 6] = [
    ANALYSIS_HELP,
    Binding::new(2, "Endian", AnalysisAction::Decoder(Setting::Endian))
        .documented("Cycle little, big and inferred byte order"),
    Binding::new(3, "Raw", AnalysisAction::Decoder(Setting::Raw))
        .documented("Toggle raw addressing"),
    Binding::new(4, "Base", AnalysisAction::Decoder(Setting::Base))
        .documented("Edit the raw address base"),
    Binding::new(5, "ArmRev", AnalysisAction::Decoder(Setting::ArmRevision))
        .documented("Cycle the ARM instruction revision override"),
    Binding::new(6, "CPU", AnalysisAction::Decoder(Setting::Cpu))
        .documented("Cycle CPU notes, or enter the file that the decoder needs"),
];

/// HIEW 8.63 TE ObjTbl keys.
const TE_OBJECT_TABLE_BINDINGS: [Binding<AnalysisAction>; 2] = [
    ANALYSIS_HELP,
    Binding::new(
        2,
        "Flags",
        AnalysisAction::RowFlags(AnalysisPage::TeSectionFlags),
    )
    .documented("Explain the selected section's characteristics"),
];

/// HIEW 8.63 ELF header keys. Hiewbie's own pages move to Alt and the free F9.
/// HIEW 8.63 ELF header keys. Over a tolerant reading (HDR-05) PrgTbl and
/// SecTbl list the stored headers, Entry follows a stored `PT_LOAD`, and the
/// pages that need the checked image stay gray.
fn elf_header_bindings(image: &Executable, read_only: bool) -> [Binding<AnalysisAction>; 11] {
    use AnalysisAction::{Entry, Page};
    use AnalysisPage::{
        ElfLibraries, ElfPrograms, ElfSections, Exports, Fields, Imports, Regions, SymbolTable,
    };
    let inspection = image.inspection.as_deref();
    let checked = inspection.map(|_| UNCHECKED_HEADER);
    // A table of a tolerant reading opens when it lists a header.
    let table = |kind: &str, none: &'static str, unchecked: &'static str| {
        inspection?;
        if portable_header::inspected_count(image, kind) > 0 {
            return None;
        }
        let count = header_cells::cell(image, &format!("ELF.{kind}HeaderCount"))
            .and_then(|count| count.value());
        Some(if count == Some(0) { none } else { unchecked })
    };
    let programs = table(
        "Program",
        "This file declares no program headers",
        "The program header table is not stored or not valid",
    );
    let sections = table(
        "Section",
        "This file declares no section headers",
        "The section header table is not stored or not valid",
    );
    let entry = inspection.and_then(|inspection| inspection.entry_problem);
    let strict = inspection.is_none();
    [
        ANALYSIS_HELP,
        gray(edit_header_binding(read_only), checked),
        gray(
            Binding::new(4, "PrgTbl", Page(ElfPrograms))
                .documented("List the program headers")
                .disabled_if(
                    strict && image.elf_programs().is_empty(),
                    "This file declares no program headers",
                ),
            programs,
        ),
        gray(
            Binding::new(5, "Entry", Entry)
                .documented("Follow the checked file-backed entry point")
                .disabled_if(
                    strict && image.entry.is_none(),
                    "This image declares no supported entry point",
                ),
            entry,
        ),
        gray(
            Binding::new(6, "SecTbl", Page(ElfSections))
                .documented("List the section headers")
                .disabled_if(
                    strict && image.elf_sections().is_empty(),
                    "This file declares no section headers",
                ),
            sections,
        ),
        gray(
            Binding::new(7, "Librar", Page(ElfLibraries))
                .documented("List the interpreter and the DT_NEEDED libraries"),
            checked,
        ),
        gray(
            Binding::new(8, "SymTbl", Page(SymbolTable))
                .documented("List the stored symbol table entries")
                .disabled_if(
                    !portable_header::has_elf_symbol_table(image),
                    "This file has no symbol table section",
                ),
            checked,
        ),
        gray(
            Binding::new(9, "Export", Page(Exports))
                .documented("Browse parsed exports and coverage notes"),
            checked,
        ),
        gray(
            Binding::new(4, "Fields", Page(Fields))
                .modified(KeyModifiers::ALT)
                .documented("Browse header fields and their backing bytes"),
            checked,
        ),
        gray(
            Binding::new(6, "Region", Page(Regions))
                .modified(KeyModifiers::ALT)
                .documented("Browse load regions"),
            checked,
        ),
        gray(
            Binding::new(7, "Import", Page(Imports))
                .modified(KeyModifiers::ALT)
                .documented("Browse parsed imports and coverage notes"),
            checked,
        ),
    ]
}

/// The keys of the ELF tables. Over a tolerant reading (HDR-05) the tables
/// only list the stored headers.
fn elf_table_bindings(
    page: AnalysisPage,
    read_only: bool,
    inspected: bool,
    has_symbols: bool,
) -> Vec<Binding<AnalysisAction>> {
    let checked = inspected.then_some(UNCHECKED_HEADER);
    let mut bindings = vec![ANALYSIS_HELP];
    if matches!(page, AnalysisPage::ElfPrograms | AnalysisPage::ElfSections) {
        bindings.push(gray(
            Binding::new(3, "Edit", AnalysisAction::EditTableRow)
                .documented("Edit the selected header's numeric fields")
                .disabled_if(read_only, "The document is open read-only"),
            checked,
        ));
    }
    if page == AnalysisPage::ElfSections {
        bindings.push(gray(
            Binding::new(6, "GoLink", AnalysisAction::ElfSectionLink)
                .documented("Select the section that sh_link names"),
            checked,
        ));
        bindings.push(gray(
            Binding::new(7, "GoInfo", AnalysisAction::ElfSectionInfo)
                .documented("Select the section that sh_info names"),
            checked,
        ));
    }
    if page == AnalysisPage::SymbolTable {
        bindings.push(symbol_table_filter_binding(has_symbols));
    }
    bindings
}

/// The name mask of a stored ELF or Mach-O symbol table (HDR-27).
fn symbol_table_filter_binding(has_symbols: bool) -> Binding<AnalysisAction> {
    Binding::new(9, "Filter", AnalysisAction::FilterSymbolTable)
        .documented("Filter the entries with a wildcard name mask")
        .disabled_if(!has_symbols, "The symbol table cannot be read")
}

/// Gray a key for `reason`; without one the key keeps its own state.
fn gray(binding: Binding<AnalysisAction>, reason: Option<&'static str>) -> Binding<AnalysisAction> {
    match reason {
        Some(reason) => binding.disabled_if(true, reason),
        None => binding,
    }
}

/// HIEW 8.63 Mach-O header keys. Hiewbie's own pages move to Alt and the free F9.
fn macho_header_bindings(image: &Executable, read_only: bool) -> [Binding<AnalysisAction>; 14] {
    use AnalysisAction::{Entry, Header, Page};
    use AnalysisPage::{
        Exports, Fields, Imports, LoadCommands, MachOFlags, MachOSections, MachOSegments, Overview,
        Regions, SymbolTable,
    };
    let inspection = image.inspection.as_deref();
    let checked = inspection.map(|_| UNCHECKED_HEADER);
    let strict = inspection.is_none();
    let flags = inspection
        .filter(|_| portable_header::macho_flags(image).is_none())
        .map(|_| "The header flags are not stored");
    let entry = inspection.and_then(|inspection| inspection.entry_problem);
    [
        ANALYSIS_HELP,
        gray(
            Binding::new(2, "Flags", Page(MachOFlags))
                .documented("Explain the header flags")
                .disabled_if(
                    portable_header::macho_flags(image).unwrap_or(0) == 0,
                    "The Mach-O header sets no flags",
                ),
            flags,
        ),
        gray(edit_header_binding(read_only), checked),
        Binding::new(4, "GoHdr", Header).documented("Go to the Mach-O header"),
        gray(
            Binding::new(5, "Entry", Entry)
                .documented("Follow the checked file-backed entry point")
                .disabled_if(
                    strict && image.entry.is_none(),
                    "This image declares no supported entry point",
                ),
            entry,
        ),
        gray(
            Binding::new(6, "SecTbl", Page(MachOSections))
                .documented("List the sections")
                .disabled_if(
                    strict && image.macho_sections().is_empty(),
                    "This image declares no sections",
                ),
            inspected_macho_table(image, "Section"),
        ),
        gray(
            Binding::new(7, "SymTbl", Page(SymbolTable))
                .documented("List the stored nlist entries")
                .disabled_if(
                    !portable_header::has_macho_symbol_table(image),
                    "This image has no LC_SYMTAB symbol table",
                ),
            checked,
        ),
        Binding::new(8, "Header", Page(Overview)).documented("Return to the Mach-O header"),
        gray(
            Binding::new(9, "Export", Page(Exports))
                .documented("Browse parsed exports and coverage notes"),
            checked,
        ),
        gray(
            Binding::new(10, "LdCmd", Page(LoadCommands)).documented("List the load commands"),
            inspected_macho_table(image, "Command"),
        ),
        gray(
            Binding::new(11, "SegTbl", Page(MachOSegments))
                .documented("List the segment commands")
                .disabled_if(
                    strict && image.macho_segments().is_empty(),
                    "This image declares no segment commands",
                ),
            inspected_macho_table(image, "Segment"),
        ),
        gray(
            Binding::new(4, "Fields", Page(Fields))
                .modified(KeyModifiers::ALT)
                .documented("Browse header fields and their backing bytes"),
            checked,
        ),
        gray(
            Binding::new(6, "Region", Page(Regions))
                .modified(KeyModifiers::ALT)
                .documented("Browse load regions"),
            checked,
        ),
        gray(
            Binding::new(7, "Import", Page(Imports))
                .modified(KeyModifiers::ALT)
                .documented("Browse parsed imports and coverage notes"),
            checked,
        ),
    ]
}

/// Why a Mach-O table of a tolerant reading (HDR-05) cannot open: it lists
/// no stored row, because the file declares none or because the load
/// commands that hold them cannot be read.
fn inspected_macho_table(image: &Executable, table: &str) -> Option<&'static str> {
    image.inspection.as_ref()?;
    if portable_header::inspected_count(image, table) > 0 {
        return None;
    }
    let complete = portable_header::macho_commands_complete(image);
    Some(match (table, complete) {
        ("Command", true) => "This image declares no load commands",
        ("Command", false) => "The load commands are not stored or not valid",
        ("Section", true) => "This image declares no sections",
        ("Section", false) => "The commands that hold the sections are not stored or not valid",
        (_, true) => "This image declares no segment commands",
        (_, false) => "The load commands are not stored or not valid",
    })
}

fn macho_table_bindings(
    image: &Executable,
    page: AnalysisPage,
    selected: usize,
    has_symbols: bool,
) -> Vec<Binding<AnalysisAction>> {
    use AnalysisAction::{Page, RowFlags};
    use AnalysisPage::{MachOSectionFlags, MachOSections, MachOSegmentFlags, MachOSegments};
    let mut bindings = vec![ANALYSIS_HELP];
    let strict = image.inspection.is_none();
    // Over a tolerant reading (HDR-05) a row's flags need a stored value.
    let unread = |table: &str, reason: &'static str| {
        (!strict && portable_header::row_flags(image, table, selected, |_| None).is_none())
            .then_some(reason)
    };
    if page == MachOSections {
        bindings.push(gray(
            Binding::new(2, "Flags", RowFlags(MachOSectionFlags))
                .documented("Explain the selected section's type and attributes"),
            unread("Section", "The selected section's flags are not stored"),
        ));
        bindings.push(gray(
            Binding::new(11, "SegTbl", Page(MachOSegments))
                .documented("List the segment commands")
                .disabled_if(
                    strict && image.macho_segments().is_empty(),
                    "This image declares no segment commands",
                ),
            inspected_macho_table(image, "Segment"),
        ));
    }
    if page == MachOSegments {
        let flags = portable_header::row_flags(image, "Segment", selected, |index| {
            image
                .macho_segments()
                .get(index)
                .map(|segment| segment.flags)
        });
        bindings.push(gray(
            Binding::new(2, "Flags", RowFlags(MachOSegmentFlags))
                .documented("Explain the selected segment's flags")
                .disabled_if(
                    flags.unwrap_or(0) == 0,
                    "The selected segment sets no flags",
                ),
            unread("Segment", "The selected segment's flags are not stored"),
        ));
        bindings.push(gray(
            Binding::new(6, "SecTbl", Page(MachOSections))
                .documented("List the sections")
                .disabled_if(
                    strict && image.macho_sections().is_empty(),
                    "This image declares no sections",
                ),
            inspected_macho_table(image, "Section"),
        ));
    }
    if page == AnalysisPage::SymbolTable {
        bindings.push(symbol_table_filter_binding(has_symbols));
    }
    bindings
}

fn field_bindings(read_only: bool) -> [Binding<AnalysisAction>; 2] {
    [
        ANALYSIS_HELP,
        Binding::new(3, "Edit", AnalysisAction::EditField)
            .documented("Review and stage the selected numeric header field")
            .disabled_if(read_only, "The document is open read-only"),
    ]
}

/// F3 opens HIEW 8.63's header list of the window's format.
fn edit_header_binding(read_only: bool) -> Binding<AnalysisAction> {
    Binding::new(3, "Edit", AnalysisAction::PeEdit(pe_edit::Action::Edit))
        .documented("Edit the header fields in a list")
        .disabled_if(read_only, "The document is open read-only")
}

const fn unavailable(
    slot: u8,
    label: &'static str,
    reason: &'static str,
) -> Binding<AnalysisAction> {
    Binding::new(slot, label, AnalysisAction::Unavailable)
        .documented(reason)
        .disabled_if(true, reason)
}

/// HIEW 8.63 PE header keys. Over a tolerant reading (HDR-05) the keys whose
/// structures are stored and valid stay active; the directory tables need a
/// checked image.
fn pe_summary_bindings(
    image: &Executable,
    rows: Option<PeSymbolRows>,
    read_only: bool,
) -> [Binding<AnalysisAction>; 16] {
    use AnalysisAction::{Entry, Header, Help, Page, Timestamp, Tls};
    use AnalysisPage::{DosStubHeader, Exports, Imports, PeDirectories, PeResources, Regions};
    let inspection = image.inspection.as_deref();
    let checked = inspection.map(|_| UNCHECKED_HEADER);
    let [flags, edit] = pe_edit::summary_bindings(read_only);
    let symbols = checked.or_else(|| {
        rows.is_none()
            .then_some("The PE symbol tables could not be read")
    });
    let flags = gray(
        flags,
        (inspection.is_some() && !pe_header::has_header_flags(image))
            .then_some("The header flags are not stored or not valid"),
    );
    let entry = inspection.and_then(|inspection| inspection.entry_problem);
    let table = (inspection.is_some() && !te_header::has_section_table(image))
        .then_some("The section table is not stored");
    let gohdr = (inspection.is_some() && pe_header::header_address(image).is_none())
        .then_some("The PE signature offset is not stored or not valid");
    [
        Binding::help_key(Help),
        flags,
        gray(edit, checked),
        gray(
            Binding::new(4, "GoHdr", Header).documented("Go to the PE signature"),
            gohdr,
        ),
        gray(
            Binding::new(5, "Entry", Entry).documented("Follow the file-backed entry point"),
            entry,
        ),
        gray(
            Binding::new(6, "ObjTbl", Page(Regions)).documented("Inspect sections"),
            table,
        ),
        // A bound DLL or an address table alone supplies no import rows.
        gray(
            Binding::new(7, "Import", Page(Imports))
                .documented("Inspect import records")
                .disabled_if(
                    !rows.is_some_and(|rows| rows.imports),
                    "No stored import entries are available",
                ),
            symbols,
        ),
        Binding::new(8, "OldHdr", Page(DosStubHeader))
            .documented("Inspect the DOS stub header")
            .disabled_if(
                image.dos_stub.is_none(),
                "No valid DOS stub header is available",
            ),
        gray(
            Binding::new(9, "Export", Page(Exports))
                .documented("Inspect export records")
                .disabled_if(
                    !rows.is_some_and(|rows| rows.exports),
                    "No stored export entries are available",
                ),
            symbols,
        ),
        gray(
            Binding::new(10, "Dir", Page(PeDirectories))
                .documented("Show and edit the data directories"),
            checked,
        ),
        gray(
            Binding::new(11, "Tls", Tls)
                .documented("Go to the first stored TLS callback")
                .disabled_if(
                    pe_tls_callback(image).is_none(),
                    "No stored TLS callback is available",
                ),
            checked,
        ),
        gray(
            Binding::new(12, "Resour", Page(PeResources))
                .documented("Inspect resource payload records"),
            checked,
        ),
        gray(
            Binding::new(6, "StrRes", Page(AnalysisPage::PeResourceStrings))
                .modified(KeyModifiers::ALT)
                .documented("Inspect PE string-table resources"),
            checked,
        ),
        Binding::new(9, "UTC", Timestamp)
            .modified(KeyModifiers::ALT)
            .documented("Toggle UTC timestamp display"),
        gray(pe_edit::image_base_binding(read_only), checked),
        gray(
            Binding::new(4, "Except", Page(AnalysisPage::PeExceptions))
                .modified(KeyModifiers::ALT)
                .documented("Inspect exception handlers")
                .disabled_if(
                    image.pe_exceptions().is_empty(),
                    "No readable exception entries; F10 Dir has the raw table",
                ),
            checked,
        ),
    ]
}

/// The raw import table keys. A row without a readable name has no F5.
fn pe_raw_import_bindings(named: bool) -> [Binding<AnalysisAction>; 2] {
    [
        ANALYSIS_HELP,
        Binding::new(5, "Name", AnalysisAction::PeRawImportName)
            .documented("Go to the stored DLL name or function hint")
            .disabled_if(!named, "This row stores no name"),
    ]
}

/// The exception table keys. The links need a record behind the row.
fn pe_exception_bindings(image: &Executable, selected: usize) -> [Binding<AnalysisAction>; 3] {
    use pe_exceptions::Link::{Handler, Unwind};
    let missing = |link: pe_exceptions::Link| {
        image
            .pe_exceptions()
            .get(selected)
            .is_none_or(|row| link.record(image, row).is_none())
    };
    [
        ANALYSIS_HELP,
        Binding::new(5, "Handlr", AnalysisAction::PeExceptionLink(Handler))
            .documented("Go to the handler of the selected entry")
            .disabled_if(missing(Handler), "This entry has no handler in the file"),
        Binding::new(6, "Unwind", AnalysisAction::PeExceptionLink(Unwind))
            .documented("Go to the unwind record of the selected entry")
            .disabled_if(missing(Unwind), "This entry has no readable unwind record"),
    ]
}

const SYMBOL_INFO: Binding<AnalysisAction> = Binding::new(2, "Info", AnalysisAction::SymbolInfo)
    .documented("Show the stored details of the selected row");

/// The keys of a window over a symbol list.
const NESTED_LIST_BINDINGS: &[Binding<AnalysisAction>] = &[ANALYSIS_HELP, SYMBOL_INFO];

fn nested_list_help(topic: HelpTopic) -> Help {
    Help::new(topic).with_bindings(NESTED_LIST_BINDINGS)
}

fn is_info_key(key: KeyEvent) -> bool {
    match key.code {
        KeyCode::F(2) => key.modifiers.is_empty(),
        KeyCode::Char('i' | 'I') => (key.modifiers - KeyModifiers::SHIFT).is_empty(),
        _ => false,
    }
}

fn pe_import_bindings(
    filtered: bool,
    can_refer: bool,
    can_refer_any: bool,
) -> [Binding<AnalysisAction>; 13] {
    [
        ANALYSIS_HELP,
        SYMBOL_INFO,
        Binding::new(
            3,
            "byOrd",
            AnalysisAction::SortPeImports(pe_imports::Sort::Ordinal),
        )
        .documented("Sort by stored ordinal"),
        Binding::new(
            4,
            "byName",
            AnalysisAction::SortPeImports(pe_imports::Sort::Name),
        )
        .documented("Sort ordinal-only imports before named imports"),
        Binding::new(
            5,
            "byDll",
            AnalysisAction::SortPeImports(pe_imports::Sort::Dll),
        )
        .documented("Sort by import DLL name"),
        Binding::new(6, "Raw", AnalysisAction::PeRawImports)
            .documented("Show the stored import tables"),
        Binding::new(
            7,
            "DLLs",
            AnalysisAction::PeImportPicker(PeImportKind::Ordinary),
        )
        .documented("Choose an ordinary import DLL"),
        Binding::new(
            8,
            "Delay",
            AnalysisAction::PeImportPicker(PeImportKind::Delay),
        )
        .documented("Choose a delay-load DLL"),
        Binding::new(
            9,
            "FlName",
            AnalysisAction::FilterPeImports(pe_imports::MaskField::Name),
        )
        .documented("Filter by imported symbol name"),
        Binding::new(
            10,
            "FlDll",
            AnalysisAction::FilterPeImports(pe_imports::MaskField::Dll),
        )
        .documented("Filter by import DLL name"),
        Binding::new(11, "Refer", AnalysisAction::ReferPeImport)
            .documented("Find a reference to the selected import's checked slot")
            .disabled_if(!can_refer, "This row has no checked import pointer slot"),
        Binding::new(12, "RefAny", AnalysisAction::ReferAnyPeImport)
            .documented("Search code for a call or jump through any checked import slot")
            .disabled_if(
                !can_refer_any,
                "Apply a name mask matching multiple x86 imports",
            ),
        Binding::new(6, "All", AnalysisAction::PeClearImportLibrary)
            .modified(KeyModifiers::ALT)
            .documented("Clear the selected DLL descriptor")
            .disabled_if(!filtered, "No DLL descriptor is selected"),
    ]
}

fn pe_resource_bindings(can_store: bool) -> [Binding<AnalysisAction>; 5] {
    [
        ANALYSIS_HELP,
        Binding::new(
            2,
            "byType",
            AnalysisAction::SortPeResources(pe_resources::Sort::Type),
        )
        .documented("Sort by stored resource type"),
        Binding::new(
            3,
            "byOffs",
            AnalysisAction::SortPeResources(pe_resources::Sort::Offset),
        )
        .documented("Sort by ascending payload file offset"),
        Binding::new(
            4,
            "bySize",
            AnalysisAction::SortPeResources(pe_resources::Sort::Size),
        )
        .documented("Sort by descending stored payload size"),
        Binding::new(9, "Store", AnalysisAction::StorePeResource)
            .documented("Export the selected checked resource payload")
            .disabled_if(!can_store, "No checked resource payload is available"),
    ]
}

const PE_EXPORT_BINDINGS: &[Binding<AnalysisAction>] = &[
    ANALYSIS_HELP,
    Binding::new(
        2,
        "byOrd",
        AnalysisAction::SortPeExports(pe_exports::Sort::Ordinal),
    )
    .documented("Sort exports by ordinal"),
    Binding::new(
        3,
        "byOffs",
        AnalysisAction::SortPeExports(pe_exports::Sort::Address),
    )
    .documented("Sort exports by stored address"),
    Binding::new(
        4,
        "byName",
        AnalysisAction::SortPeExports(pe_exports::Sort::Name),
    )
    .documented("Sort exports by stored name"),
    Binding::new(5, "Undec", AnalysisAction::UndecorateExports)
        .documented("Show decorated C++ names as declarations, or as stored"),
    // HIEW sorts with F2 here.
    Binding::new(6, "Info", AnalysisAction::SymbolInfo)
        .documented("Show the stored details of the selected row"),
    Binding::new(9, "Filter", AnalysisAction::FilterPeExports)
        .documented("Filter exports with a wildcard name mask"),
];

fn pe_resource_string_bindings(show_filter: bool) -> [Binding<AnalysisAction>; 2] {
    [
        Binding::help_key(AnalysisAction::Help),
        Binding::new(
            9,
            if show_filter { "Filter" } else { "" },
            AnalysisAction::ResourceFilter,
        )
        .documented("Filter PE string values with a wildcard mask"),
    ]
}

const ANALYSIS_HELP: Binding<AnalysisAction> = Binding::help_key(AnalysisAction::Help);
const ENTRY: Binding<AnalysisAction> = Binding::new(5, "Entry", AnalysisAction::Entry)
    .documented("Follow the file-backed entry point");

fn header_jump(
    slot: u8,
    label: &'static str,
    command: Option<Command>,
    description: &'static str,
    success: &'static str,
    missing: &'static str,
) -> Binding<AnalysisAction> {
    if let Some(command) = command {
        Binding::new(slot, label, AnalysisAction::Follow(command, success)).documented(description)
    } else {
        unavailable(slot, label, missing)
    }
}

fn ne_bindings(ne: NeHeader, read_only: bool) -> [Binding<AnalysisAction>; 11] {
    [
        ANALYSIS_HELP,
        Binding::new(2, "Flags", AnalysisAction::Page(AnalysisPage::NeFlags))
            .documented("Inspect the recorded NE flags"),
        edit_header_binding(read_only),
        header_jump(
            4,
            "GoHdr",
            Some(Command::GotoFileTarget(ne.header.offset)),
            "Go to the NE header",
            "Moved to NE header bytes",
            "No file-backed NE header",
        ),
        ENTRY,
        Binding::new(6, "SegTbl", AnalysisAction::Page(AnalysisPage::NeSegments))
            .documented("Inspect the segment table"),
        Binding::new(7, "ModRef", AnalysisAction::Page(AnalysisPage::NeModules))
            .documented("List imported modules in reference-table order"),
        Binding::new(
            8,
            "OldHdr",
            AnalysisAction::Page(AnalysisPage::DosStubHeader),
        )
        .documented("Inspect the original DOS header and its load ranges"),
        Binding::new(9, "Export", AnalysisAction::Page(AnalysisPage::NeExports))
            .documented("Browse named NE exports"),
        Binding::new(
            10,
            "SelfLd",
            if ne.self_loader.is_some() {
                AnalysisAction::Page(AnalysisPage::NeSelfLoader)
            } else {
                AnalysisAction::NoOp
            },
        )
        .documented("Inspect the Win16 self-loader table when present"),
        header_jump(
            2,
            "SegRaw",
            ne.segment_table
                .map(|range| Command::GotoFileTarget(range.offset)),
            "Go to the raw segment table bytes",
            "Moved to NE segment table bytes",
            "No file-backed NE segment table",
        )
        .modified(KeyModifiers::CONTROL),
    ]
}

/// HIEW's NE keys over the tolerant reading of an NE header (HDR-05). A key
/// is gray when the structure it needs is not stored or not valid, or when
/// it needs the checked image.
fn ne_inspection_bindings(image: &Executable) -> [Binding<AnalysisAction>; 11] {
    let inspection = image.inspection.as_deref();
    let checked = Some(UNCHECKED_HEADER);
    let valid = |name: &str| inspection.and_then(|inspection| inspection.valid(name));
    let header = ne_header::header_offset(image);
    // The first descriptor's first byte, when the file stores it.
    let table = inspection
        .and_then(|inspection| inspection.field("Segment[0].Sector"))
        .filter(|field| field.bytes.first().is_some_and(Option::is_some))
        .map(|field| field.range.offset);
    [
        ANALYSIS_HELP,
        gray(
            Binding::new(2, "Flags", AnalysisAction::Page(AnalysisPage::NeFlags))
                .documented("Inspect the recorded NE flags"),
            valid("NE.Flags")
                .is_none()
                .then_some("The NE flags are not stored or not valid"),
        ),
        gray(edit_header_binding(false), checked),
        header_jump(
            4,
            "GoHdr",
            header.map(Command::GotoFileTarget),
            "Go to the NE header",
            "Moved to NE header bytes",
            "No file-backed NE header",
        ),
        gray(
            ENTRY,
            inspection.and_then(|inspection| inspection.entry_problem),
        ),
        gray(
            Binding::new(6, "SegTbl", AnalysisAction::Page(AnalysisPage::NeSegments))
                .documented("Inspect the segment table"),
            table.is_none().then_some("The segment table is not stored"),
        ),
        gray(
            Binding::new(7, "ModRef", AnalysisAction::Page(AnalysisPage::NeModules))
                .documented("List imported modules in reference-table order"),
            checked,
        ),
        Binding::new(
            8,
            "OldHdr",
            AnalysisAction::Page(AnalysisPage::DosStubHeader),
        )
        .documented("Inspect the original DOS header and its load ranges"),
        gray(
            Binding::new(9, "Export", AnalysisAction::Page(AnalysisPage::NeExports))
                .documented("Browse named NE exports"),
            checked,
        ),
        gray(
            Binding::new(10, "SelfLd", AnalysisAction::NoOp)
                .documented("Inspect the Win16 self-loader table when present"),
            checked,
        ),
        header_jump(
            2,
            "SegRaw",
            table.map(Command::GotoFileTarget),
            "Go to the raw segment table bytes",
            "Moved to NE segment table bytes",
            "No file-backed NE segment table",
        )
        .modified(KeyModifiers::CONTROL),
    ]
}

fn ne_loader_bindings(loader: NeSelfLoader) -> [Binding<AnalysisAction>; 7] {
    [
        ANALYSIS_HELP,
        header_jump(
            2,
            "ReLoad",
            loader.reload.map(Command::GotoFileTarget),
            "Go to the reload procedure",
            "Moved to the Win16 self-loader procedure",
            "No checked reload procedure",
        ),
        unavailable(3, "Alloc", "No checked memory allocation procedure"),
        unavailable(4, "Entry", "No checked entry-number procedure"),
        header_jump(
            5,
            "Start",
            loader.startup.map(Command::GotoFileTarget),
            "Go to the startup procedure",
            "Moved to the Win16 self-loader procedure",
            "No checked startup procedure",
        ),
        header_jump(
            6,
            "Exit",
            loader.exit.map(Command::GotoFileTarget),
            "Go to the exit procedure",
            "Moved to the Win16 self-loader procedure",
            "No checked exit procedure",
        ),
        unavailable(7, "Owner", "No checked set-owner procedure"),
    ]
}

const LEGACY_EXPORT_BINDINGS: &[Binding<AnalysisAction>] = &[
    ANALYSIS_HELP,
    Binding::new(
        2,
        "byOrd",
        AnalysisAction::SortLegacyExports(legacy_exports::Sort::Ordinal),
    )
    .documented("Sort exports by ordinal"),
    Binding::new(
        3,
        "byOffs",
        AnalysisAction::SortLegacyExports(legacy_exports::Sort::Offset),
    )
    .documented("Sort exports by file offset"),
    Binding::new(
        4,
        "byName",
        AnalysisAction::SortLegacyExports(legacy_exports::Sort::Name),
    )
    .documented("Sort exports by name"),
    Binding::new(9, "Filter", AnalysisAction::FilterLegacyExports)
        .documented("Filter export names with a wildcard mask"),
];

const NE_SEGMENT_BINDINGS: &[Binding<AnalysisAction>] = &[
    ANALYSIS_HELP,
    unavailable(3, "Edit", "Structured segment editing is unavailable"),
];

fn netware_bindings(module: &NetWareHeader, read_only: bool) -> [Binding<AnalysisAction>; 10] {
    [
        ANALYSIS_HELP,
        Binding::new(2, "Flags", AnalysisAction::Page(AnalysisPage::NetwareFlags))
            .documented("Show module flags"),
        edit_header_binding(read_only),
        header_jump(
            4,
            "Unload",
            module.unload.map(Command::GotoFileTarget),
            "Go to the check-unload procedure",
            "Moved to NetWare check-unload procedure",
            "No file-backed NetWare check-unload procedure",
        ),
        ENTRY,
        header_jump(
            6,
            "Exit",
            module.exit.map(Command::GotoFileTarget),
            "Go to the exit procedure",
            "Moved to NetWare exit procedure",
            "No file-backed NetWare exit procedure",
        ),
        Binding::new(
            7,
            "Librar",
            AnalysisAction::Page(AnalysisPage::NetwareLibraries),
        )
        .documented("Show autoload libraries"),
        header_jump(
            2,
            "Custom",
            module
                .custom
                .map(|range| Command::GotoFileTarget(range.offset)),
            "Go to the custom data",
            "Moved to NetWare custom data",
            "No file-backed NetWare custom data",
        )
        .modified(KeyModifiers::CONTROL),
        header_jump(
            9,
            "Code",
            module
                .code
                .map(|range| Command::GotoFileTarget(range.offset)),
            "Go to the code start",
            "Moved to NetWare code",
            "No file-backed NetWare code",
        )
        .modified(KeyModifiers::CONTROL),
        header_jump(
            10,
            "Data",
            module
                .data
                .map(|range| Command::GotoFileTarget(range.offset)),
            "Go to the initialized data",
            "Moved to NetWare initialized data",
            "No file-backed NetWare initialized data",
        )
        .modified(KeyModifiers::CONTROL),
    ]
}

/// HIEW 8.63 NetWare keys over a tolerant reading (UX register HDR-05):
/// the jumps whose targets are stored and valid stay active.
fn netware_inspection_bindings(image: &Executable) -> [Binding<AnalysisAction>; 10] {
    use AnalysisAction::Page;
    use AnalysisPage::{NetwareFlags, NetwareLibraries};
    let inspection = image.inspection.as_deref();
    let checked = Some(UNCHECKED_HEADER);
    let [unload, exit, custom, code, data] = netware_header::inspected_targets(image);
    // The procedures lie in the code image of an unpacked version 4 module;
    // the code, data and custom ranges are file offsets (H21-07).
    let (unload_missing, exit_missing) = match netware_header::procedure_problem(image) {
        None => (
            "No file-backed NetWare check-unload procedure",
            "No file-backed NetWare exit procedure",
        ),
        Some(netware_header::ProcedureProblem::Packed) => (
            "The check-unload procedure of a packed module is not stored",
            "The exit procedure of a packed module is not stored",
        ),
        Some(netware_header::ProcedureProblem::OtherVersion) => (
            "Only a version 4 header has a checked check-unload procedure",
            "Only a version 4 header has a checked exit procedure",
        ),
        Some(netware_header::ProcedureProblem::VersionNotStored) => (
            "The header version is not stored",
            "The header version is not stored",
        ),
    };
    [
        ANALYSIS_HELP,
        gray(
            Binding::new(2, "Flags", Page(NetwareFlags)).documented("Show module flags"),
            inspection
                .and_then(|inspection| inspection.valid("NetWare.Flags"))
                .is_none()
                .then_some("The module flags are not stored or not valid"),
        ),
        gray(edit_header_binding(false), checked),
        header_jump(
            4,
            "Unload",
            unload.map(Command::GotoFileTarget),
            "Go to the check-unload procedure",
            "Moved to NetWare check-unload procedure",
            unload_missing,
        ),
        gray(
            ENTRY,
            inspection.and_then(|inspection| inspection.entry_problem),
        ),
        header_jump(
            6,
            "Exit",
            exit.map(Command::GotoFileTarget),
            "Go to the exit procedure",
            "Moved to NetWare exit procedure",
            exit_missing,
        ),
        gray(
            Binding::new(7, "Librar", Page(NetwareLibraries)).documented("Show autoload libraries"),
            checked,
        ),
        header_jump(
            2,
            "Custom",
            custom.map(Command::GotoFileTarget),
            "Go to the custom data",
            "Moved to NetWare custom data",
            "No file-backed NetWare custom data",
        )
        .modified(KeyModifiers::CONTROL),
        header_jump(
            9,
            "Code",
            code.map(Command::GotoFileTarget),
            "Go to the code start",
            "Moved to NetWare code",
            "No file-backed NetWare code",
        )
        .modified(KeyModifiers::CONTROL),
        header_jump(
            10,
            "Data",
            data.map(Command::GotoFileTarget),
            "Go to the initialized data",
            "Moved to NetWare initialized data",
            "No file-backed NetWare initialized data",
        )
        .modified(KeyModifiers::CONTROL),
    ]
}

/// The file bytes that the DOS panel's jumps reach.
#[derive(Clone, Copy)]
struct DosTargets {
    overlay: Option<FileOffset>,
    load: Option<FileOffset>,
    entry: Option<FileOffset>,
    newer_header: Option<FileOffset>,
}

impl DosTargets {
    fn checked(dos: DosHeader) -> Self {
        Self {
            overlay: dos.overlay.map(|range| range.offset),
            load: (dos.load.len != 0).then_some(dos.load.offset),
            entry: dos.entry_file_offset(),
            newer_header: dos.newer_header,
        }
    }

    /// HIEW 8.63 derives a stub's targets from its stored words; hiewbie
    /// offers each one that lies within the image's bytes.
    fn stub(image: &Executable, stub: DosStub) -> Self {
        let len = image.slice.len;
        Self {
            overlay: stub.file_offset(stub.image_size(), len),
            load: stub.file_offset(stub.load_offset(), len),
            entry: stub.file_offset(stub.entry_offset(), len),
            newer_header: super::dos_header::offers_new_exe(image, stub)
                .then_some(stub.newer_header),
        }
    }
}

/// Which DOS window the bindings serve.
#[derive(Clone, Copy, Eq, PartialEq)]
enum DosPanel {
    /// The header of an MZ image.
    Root,
    /// OldHdr: the stub before a newer header.
    Stub,
    /// HIEW's MZ window on a file without an executable header (FK-19).
    Raw,
}

/// Help notes for HIEW's MZ window on a file without an executable header.
const RAW_MZ_NOTES: [&str; 3] = [
    "No executable format is recognized, so the window reads the first 40h bytes as an MZ header, as HIEW 8.63 does. Bytes past the end of the file read as zero.",
    "GoOvr, Image and Entry are gray when their target lies past the end of the file; HIEW moves to the end of the file instead.",
    "Edit opens HIEW's DOS header list over the same bytes. Fields past the end of the file read as zero and cannot be changed.",
];

/// Help notes for HIEW's MZ window over a DOS header that fails its checks
/// (UX register HDR-05).
const FAILED_MZ_NOTES: [&str; 3] = [
    "The DOS header fails its checks, so the window shows the words that the file stores: ?? marks a byte past the end of the file and red a word that fails its check.",
    "GoOvr, Image and Entry are gray when a word that locates their target is not stored or not valid.",
    "Edit opens HIEW's DOS header list over the same bytes when the file stores the whole header.",
];

/// HIEW 8.63 grays NewExe and NewHdr in its MZ window on a file without an
/// executable header, even when 3Ch points into the file.
const NO_NEWER_HEADER: &str = "No newer executable header is recognized";

/// What F3 Edit does in a DOS header window.
/// The MZ window keys. F3 opens HIEW 8.63's DOS header list in every MZ
/// window: a DOS program and its overlays, an OldHdr stub and a file without
/// an executable header.
fn dos_bindings(
    dos: DosTargets,
    image: FileOffset,
    panel: DosPanel,
    selected: usize,
    overlay_count: usize,
    read_only: bool,
) -> [Binding<AnalysisAction>; 10] {
    [
        ANALYSIS_HELP,
        header_jump(
            2,
            "GoOvr",
            dos.overlay.map(Command::GotoFileTarget),
            "Go to the overlay",
            "Moved to DOS overlay bytes",
            "No file-backed DOS overlay",
        ),
        Binding::new(3, "Edit", AnalysisAction::PeEdit(pe_edit::Action::Edit))
            .documented("Edit the DOS header words")
            .disabled_if(read_only, "The document is open read-only"),
        header_jump(
            4,
            "Image",
            dos.load.map(Command::GotoFileTarget),
            "Go to the load module",
            "Moved to DOS load module bytes",
            "No file-backed DOS load module",
        ),
        if panel != DosPanel::Root || selected != 0 {
            header_jump(
                5,
                "Entry",
                dos.entry.map(Command::GotoFileTarget),
                "Follow the DOS entry point",
                "Moved to the file-backed DOS entry",
                "No file-backed DOS entry",
            )
        } else {
            ENTRY
        },
        if panel == DosPanel::Raw {
            unavailable(6, "NewExe", NO_NEWER_HEADER)
        } else {
            header_jump(
                6,
                "NewExe",
                dos.newer_header.map(Command::GotoFileTarget),
                "Go to the newer executable header",
                "Moved to newer executable header bytes",
                "No file-backed newer executable header",
            )
        },
        match panel {
            DosPanel::Stub => {
                Binding::new(8, "NewHdr", AnalysisAction::Page(AnalysisPage::Overview))
                    .documented("Return to the newer executable header")
            }
            DosPanel::Root => unavailable(8, "NewHdr", "Nested DOS header browsing is unavailable"),
            DosPanel::Raw => unavailable(8, "NewHdr", NO_NEWER_HEADER),
        },
        header_jump(
            10,
            "GoHdr",
            Some(Command::GotoFileTarget(image)),
            "Go to the DOS header",
            "Moved to DOS header bytes",
            "No file-backed DOS header",
        ),
        Binding::new(
            11,
            "Prev",
            AnalysisAction::DosOverlay(selected.saturating_sub(1)),
        )
        .documented("Show the previous DOS header")
        .disabled_if(selected == 0, "Previous overlay header is unavailable"),
        Binding::new(12, "Next", AnalysisAction::DosOverlay(selected + 1))
            .documented("Show the next DOS header")
            .disabled_if(
                selected >= overlay_count,
                "Next overlay header is unavailable",
            ),
    ]
}

fn linear_summary_bindings(image: &Executable, read_only: bool) -> [Binding<AnalysisAction>; 10] {
    use AnalysisAction::Page;
    use AnalysisPage::{DosStubHeader, LinearExports, LinearFlags, LinearImports, LinearObjects};
    [
        ANALYSIS_HELP,
        Binding::new(2, "Flags", Page(LinearFlags)).documented("Inspect linear module flags"),
        edit_header_binding(read_only),
        header_jump(
            4,
            "GoHdr",
            linear_header::signature_offset(image).map(Command::GotoFileTarget),
            "Go to the LE or LX signature",
            "Moved to the linear header bytes",
            "No file-backed linear header",
        ),
        ENTRY,
        Binding::new(6, "ObjTbl", Page(LinearObjects)).documented("Inspect checked objects"),
        Binding::new(7, "Import", Page(LinearImports)).documented("List imported modules"),
        Binding::new(8, "OldHdr", Page(DosStubHeader))
            .documented("Inspect the checked DOS stub header")
            .disabled_if(
                image.dos_stub.is_none(),
                "No valid DOS stub header is available",
            ),
        Binding::new(9, "Export", Page(LinearExports))
            .documented("Inspect names and entry records"),
        Binding::new(10, "EntDDB", AnalysisAction::NoOp).documented("Keep the linear summary open"),
    ]
}

/// HIEW's LE/LX keys over the tolerant reading of an LE or LX header
/// (HDR-05). A key is gray when the structure it needs is not stored or not
/// valid, or when it needs the checked image.
fn linear_inspection_bindings(image: &Executable) -> [Binding<AnalysisAction>; 10] {
    use AnalysisAction::Page;
    use AnalysisPage::{DosStubHeader, LinearExports, LinearFlags, LinearImports, LinearObjects};
    let inspection = image.inspection.as_deref();
    let checked = Some(UNCHECKED_HEADER);
    let flags = format!("{}.Flags", image.format);
    // The first object row's first byte, when the file stores it.
    let table = inspection
        .and_then(|inspection| inspection.field("Object[0].VirtualSize"))
        .is_some_and(|field| field.bytes.first().is_some_and(Option::is_some));
    [
        ANALYSIS_HELP,
        gray(
            Binding::new(2, "Flags", Page(LinearFlags)).documented("Inspect linear module flags"),
            inspection
                .and_then(|inspection| inspection.valid(&flags))
                .is_none()
                .then_some("The module flags are not stored or not valid"),
        ),
        gray(edit_header_binding(false), checked),
        header_jump(
            4,
            "GoHdr",
            linear_header::signature_offset(image).map(Command::GotoFileTarget),
            "Go to the LE or LX signature",
            "Moved to the linear header bytes",
            "No file-backed linear header",
        ),
        gray(
            ENTRY,
            inspection.and_then(|inspection| inspection.entry_problem),
        ),
        gray(
            Binding::new(6, "ObjTbl", Page(LinearObjects)).documented("Inspect checked objects"),
            (!table).then_some("The object table is not stored"),
        ),
        gray(
            Binding::new(7, "Import", Page(LinearImports)).documented("List imported modules"),
            checked,
        ),
        Binding::new(8, "OldHdr", Page(DosStubHeader))
            .documented("Inspect the original DOS header and its load ranges"),
        gray(
            Binding::new(9, "Export", Page(LinearExports))
                .documented("Inspect names and entry records"),
            checked,
        ),
        Binding::new(10, "EntDDB", AnalysisAction::NoOp).documented("Keep the linear summary open"),
    ]
}

const LINEAR_OBJECT_BINDINGS: &[Binding<AnalysisAction>] = &[
    ANALYSIS_HELP,
    unavailable(3, "Edit", "Structured object editing is unavailable"),
];

fn pe_tls_callback(image: &Executable) -> Option<StructureRef> {
    let index = image
        .records
        .iter()
        .position(|record| record.kind == StructureKind::TlsCallback)?;
    image.structure_ref(index)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ImageRowsOrigin {
    format: BinaryFormat,
    generation: u64,
    slice: FileRange,
    selected_slice: Option<usize>,
}

impl From<&Executable> for ImageRowsOrigin {
    fn from(image: &Executable) -> Self {
        Self {
            format: image.format,
            generation: image.generation,
            slice: image.slice,
            selected_slice: image.selected_slice,
        }
    }
}

const STALE_IMAGE_ROWS: &str = "Metadata selection is stale. Reopen the current image's list.";

pub(super) struct AnalysisDialog {
    pub page: AnalysisPage,
    pub selected: usize,
    pub detail_scroll: usize,
    /// The visible lines of a symbol list, and of a window over it.
    pub(super) scroll: ListScroll,
    pub(super) nested_scroll: ListScroll,
    /// The `Info` window over a symbol list (HDR-28).
    pub(super) symbol_info: Option<SymbolInfo>,
    pub(super) coff_auxiliary: Option<usize>,
    pub(super) pe_resource_order: Option<Vec<usize>>,
    /// Tab in the PE resource list shows the addresses of the payloads.
    pub(super) pe_resource_addresses: bool,
    pub(super) pe_imports: Option<Box<pe_imports::ImportList>>,
    pub(super) pe_import_picker: Option<PeImportPicker>,
    pe_raw_imports: Option<Box<pe_raw_imports::RawImports>>,
    symbol_table: Option<Box<symbol_table_filter::SymbolTableFilter>>,
    pub(super) pe_exports: Option<Box<pe_exports::ExportList>>,
    pub help: Option<Help>,
    timestamp_utc: bool,
    layout: Option<FileLayoutSnapshot>,
    rows_origin: Option<ImageRowsOrigin>,
    pub(super) resource_filter_input: Option<Box<TextField>>,
    pub(super) resource_filter_history: History<String>,
    pub(super) resource_filter: ResourceMask,
    resource_filter_hint: bool,
    pub(super) legacy_exports: Option<Box<legacy_exports::ExportList>>,
    field_scope: Option<FieldScope>,
    field_rows: Option<Vec<usize>>,
    field_edit: bool,
    pe_edit: Option<pe_edit::PeEdit>,
    /// HIEW's alert after Enter in a universal member table (MACHO-04).
    member_alert: Option<MemberAlert>,
}

/// HIEW's alert over a universal member table, before hiewbie reads the
/// member that Enter picked (UX register MACHO-04).
#[derive(Clone, Debug, PartialEq, Eq)]
enum MemberAlert {
    /// The alert shows; any key closes it.
    Showing(String),
    /// The alert closed, so Enter goes on to read the member.
    Closed,
}

impl AnalysisDialog {
    /// The text of HIEW's member alert while it shows (MACHO-04).
    pub(super) fn member_alert_message(&self) -> Option<&str> {
        match &self.member_alert {
            Some(MemberAlert::Showing(message)) => Some(message),
            _ => None,
        }
    }

    /// The header window under a table that opens over it, such as G.
    fn header_under(&self) -> Self {
        Self {
            page: AnalysisPage::Overview,
            selected: 0,
            detail_scroll: 0,
            scroll: ListScroll::default(),
            nested_scroll: ListScroll::default(),
            symbol_info: None,
            coff_auxiliary: None,
            pe_resource_order: None,
            pe_resource_addresses: false,
            pe_imports: None,
            pe_import_picker: None,
            pe_raw_imports: None,
            symbol_table: None,
            pe_exports: None,
            help: None,
            timestamp_utc: self.timestamp_utc,
            layout: None,
            rows_origin: None,
            resource_filter_input: None,
            resource_filter_history: History::default(),
            resource_filter: ResourceMask::default(),
            resource_filter_hint: false,
            legacy_exports: None,
            field_scope: None,
            field_rows: None,
            field_edit: false,
            pe_edit: None,
            member_alert: None,
        }
    }

    /// The caret of a header editor or a filter.
    pub(super) fn caret(&self) -> Option<CaretMode> {
        if self.help.is_some() {
            return None;
        }
        if let Some(caret) = self.pe_edit.as_ref().and_then(pe_edit::PeEdit::caret) {
            return Some(caret);
        }
        self.paste_limit()?;
        match &self.resource_filter_input {
            Some(input) => Some(input.caret_mode()),
            None => self.wildcard_filter().map(FilterInput::caret_mode),
        }
    }

    #[cfg(test)]
    pub(super) fn uses_utc_timestamp(&self) -> bool {
        self.timestamp_utc
    }

    fn wildcard_filter(&self) -> Option<&FilterInput> {
        match self.page {
            AnalysisPage::Imports => self.pe_imports.as_ref()?.filter(),
            AnalysisPage::Exports => self.pe_exports.as_ref()?.filter(),
            AnalysisPage::SymbolTable => self.symbol_table.as_ref()?.filter(),
            AnalysisPage::NeExports | AnalysisPage::LinearExports => {
                self.legacy_exports.as_ref()?.filter()
            }
            _ => None,
        }
    }

    fn wildcard_filter_mut(&mut self) -> Option<&mut FilterInput> {
        match self.page {
            AnalysisPage::Imports => self.pe_imports.as_mut()?.filter_mut(),
            AnalysisPage::Exports => self.pe_exports.as_mut()?.filter_mut(),
            AnalysisPage::SymbolTable => self.symbol_table.as_mut()?.filter_mut(),
            AnalysisPage::NeExports | AnalysisPage::LinearExports => {
                self.legacy_exports.as_mut()?.filter_mut()
            }
            _ => None,
        }
    }

    pub(super) fn has_filter_prompt(&self) -> bool {
        self.wildcard_filter().is_some() || self.resource_filter_input.is_some()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        if self.help.is_some() {
            return None;
        }
        if let Some(input) = &self.resource_filter_input {
            return input.active_caret().map(|_| input.limit());
        }
        self.wildcard_filter()?.paste_limit()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) -> Result<(), &'static str> {
        if self.paste_limit().is_none() {
            return Ok(());
        }
        if let Some(input) = &mut self.resource_filter_input {
            input.paste(data)?;
        } else if let Some(input) = self.wildcard_filter_mut() {
            input.paste(data);
        }
        Ok(())
    }

    fn show_page(&mut self, page: AnalysisPage, image: Option<&Executable>) {
        self.page = page;
        self.selected = 0;
        self.detail_scroll = 0;
        self.scroll = ListScroll::default();
        self.coff_auxiliary = None;
        self.symbol_info = None;
        self.pe_resource_order = image
            .filter(|_| page == AnalysisPage::PeResources)
            .map(|image| (0..image.pe_resources().len()).collect());
        self.pe_imports = None;
        self.pe_import_picker = None;
        self.pe_raw_imports = None;
        self.symbol_table = None;
        self.pe_exports = None;
        self.rows_origin = image.filter(|_| page.has_image_rows()).map(Into::into);
        self.field_scope = None;
        self.field_rows = None;
        self.field_edit = false;
        self.pe_edit = None;
        if page == AnalysisPage::Fields {
            self.rebuild_field_rows(image);
        }
    }

    /// Return from the raw tables to the import list as it was.
    fn close_raw_imports(&mut self, image: Option<&Executable>) {
        let origin = self.rows_origin;
        let raw = self.pe_raw_imports.take();
        self.show_page(AnalysisPage::Imports, image);
        self.rows_origin = origin;
        if let Some(raw) = raw {
            self.selected = raw.selected;
            self.pe_imports = raw.list;
        }
    }

    fn show_field_page(
        &mut self,
        scope: Option<FieldScope>,
        edit: bool,
        image: Option<&Executable>,
    ) {
        self.show_page(AnalysisPage::Fields, image);
        self.field_scope = scope;
        self.field_edit = edit;
        self.rebuild_field_rows(image);
    }

    fn rebuild_field_rows(&mut self, image: Option<&Executable>) {
        // The field list sorts every parsed field by its file offset (HDR-01).
        if self.field_scope.is_none()
            && let Some(image) = image.filter(|image| uses_field_list(image))
        {
            let mut rows: Vec<(u64, usize)> = image
                .header_fields()
                .enumerate()
                .map(|(index, field)| (field.range.offset.get(), index))
                .collect();
            rows.sort_unstable();
            self.field_rows = Some(rows.into_iter().map(|(_, index)| index).collect());
            return;
        }
        self.field_rows = self.field_scope.and_then(|scope| {
            let image = image?;
            Some(
                image
                    .header_fields()
                    .enumerate()
                    .filter_map(|(index, field)| scope.matches(field.name).then_some(index))
                    .collect(),
            )
        });
    }

    pub(super) fn field_count(&self, image: &Executable) -> usize {
        self.field_rows
            .as_ref()
            .map_or_else(|| image.header_field_count(), Vec::len)
    }

    pub(super) fn field_index(&self, row: usize) -> Option<usize> {
        self.field_rows
            .as_ref()
            .map_or(Some(row), |rows| rows.get(row).copied())
    }

    pub(super) fn refresh_field_rows(&mut self, image: Option<&Executable>) -> bool {
        self.rows_origin = image.map(Into::into);
        self.rebuild_field_rows(image);
        let count = image.map_or(0, |image| self.field_count(image));
        self.selected = self.selected.min(count.saturating_sub(1));
        count != 0
    }

    pub(super) fn rows_stale(&self, image: Option<&Executable>) -> bool {
        self.page.has_image_rows()
            && (self.rows_origin != image.map(Into::into)
                || self
                    .rows_origin
                    .is_some_and(|origin| origin.generation == u64::MAX))
    }

    pub(super) fn structure_count(&self, image: &Executable) -> usize {
        if self.page == AnalysisPage::Structures {
            image.structure_count()
        } else {
            self.filtered_structures(image).count()
        }
    }

    pub(super) fn structure_rows_from<'a>(
        &'a self,
        image: &'a Executable,
        start: usize,
    ) -> impl Iterator<Item = (usize, std::borrow::Cow<'a, StructureRecord>)> {
        let all = self.page == AnalysisPage::Structures;
        let rows = all.then(|| image.structure_rows_from(start));
        let filtered = (!all).then(|| {
            self.filtered_structures(image)
                .skip(start)
                .map(|(index, record)| (index, std::borrow::Cow::Borrowed(record)))
        });
        rows.into_iter()
            .flatten()
            .chain(filtered.into_iter().flatten())
    }

    fn filtered_structures<'a>(
        &'a self,
        image: &'a Executable,
    ) -> impl Iterator<Item = (usize, &'a StructureRecord)> {
        let ordinary = self.pe_resource_order.is_none().then(|| {
            self.page.structure_rows(image).filter(|(_, row)| {
                self.page != AnalysisPage::PeResourceStrings
                    || self.resource_filter.matches(&row.detail)
            })
        });
        let resources = self
            .pe_resource_order
            .iter()
            .flatten()
            .filter_map(|&index| {
                let item = image.pe_resources().get(index)?;
                Some((item.record_index, image.records.get(item.record_index)?))
            });
        ordinary.into_iter().flatten().chain(resources)
    }
}

impl FieldScope {
    fn matches(self, name: &str) -> bool {
        match self {
            Self::ElfProgram(index) => name.starts_with(&format!("Program[{index}].")),
            Self::ElfSection(index) => name.starts_with(&format!("Section[{index}].")),
        }
    }
}

impl<S: ByteSource> Ui<S> {
    fn pe_import_list(&self, page: AnalysisPage) -> Option<Box<pe_imports::ImportList>> {
        (page == AnalysisPage::Imports && self.editor.executable().is_some_and(pe_header::is_pe))
            .then(|| self.editor.symbols())
            .flatten()
            .map(|table| Box::new(pe_imports::ImportList::new(table)))
    }

    fn symbol_table_filter(
        &self,
        page: AnalysisPage,
    ) -> Option<Box<symbol_table_filter::SymbolTableFilter>> {
        (page == AnalysisPage::SymbolTable)
            .then(|| self.editor.symbols())
            .flatten()
            .map(|table| Box::new(symbol_table_filter::SymbolTableFilter::new(table)))
    }

    fn pe_export_list(&self, page: AnalysisPage) -> Option<Box<pe_exports::ExportList>> {
        (page == AnalysisPage::Exports && self.editor.executable().is_some_and(pe_header::is_pe))
            .then(|| self.editor.symbols())
            .flatten()
            .map(|table| Box::new(pe_exports::ExportList::new(table, self.undecorated_exports)))
    }

    /// The image that a header page reads: the executable, or on a file
    /// without one, HIEW's MZ reading for the header window (UX register
    /// FK-19), or the tolerant reading of a recognized header that strict
    /// parsing refused (HDR-05). A DOS program whose PE or NE header strict
    /// parsing refused opens that header's window over its tolerant reading;
    /// the program keeps the other pages.
    pub(super) fn page_image(&self, page: AnalysisPage) -> Option<&Executable> {
        let inspected = || match page {
            AnalysisPage::Overview
            | AnalysisPage::Regions
            | AnalysisPage::TeSectionFlags
            | AnalysisPage::DosStubHeader
            | AnalysisPage::ElfPrograms
            | AnalysisPage::ElfSections
            | AnalysisPage::MachOFlags
            | AnalysisPage::LoadCommands
            | AnalysisPage::MachOSections
            | AnalysisPage::MachOSegments
            | AnalysisPage::MachOSectionFlags
            | AnalysisPage::MachOSegmentFlags
            | AnalysisPage::NeSegments
            | AnalysisPage::NeFlags
            | AnalysisPage::LinearObjects
            | AnalysisPage::LinearFlags
            | AnalysisPage::NetwareFlags
            | AnalysisPage::Slices => self.editor.header_inspection(),
            _ => None,
        };
        match self.editor.executable() {
            Some(image) => inspected().or(Some(image)),
            None if page == AnalysisPage::Overview => {
                self.editor.raw_dos_header().or_else(inspected)
            }
            None => inspected(),
        }
    }

    pub(super) fn open_analysis(&mut self, page: AnalysisPage) {
        self.clear_hex_entry();
        let include_symbols = page.needs_symbols();
        if self.cooperative_analysis && self.editor.analysis_preparation_needed(include_symbols) {
            self.analysis_canceled_generation = None;
            self.analysis_preparation = Some(AnalysisPreparation::Page(page));
            return;
        }
        self.editor.refresh_analysis();
        if include_symbols {
            self.editor.refresh_symbols();
        }
        self.complete_analysis_preparation(page);
    }

    /// Show the header page, or the view of an extension that names the format
    /// of a file without an executable header.
    pub(super) fn open_header(&mut self) {
        self.clear_hex_entry();
        if self.cooperative_analysis && self.editor.analysis_preparation_needed(false) {
            self.analysis_canceled_generation = None;
            self.analysis_preparation = Some(AnalysisPreparation::Header);
            return;
        }
        self.editor.refresh_analysis();
        self.complete_header_preparation();
    }

    /// Go on with what waited for the finished work of the worker.
    pub(super) fn complete_preparation(&mut self, preparation: AnalysisPreparation) {
        match preparation {
            AnalysisPreparation::Page(page) => self.complete_analysis_preparation(page),
            AnalysisPreparation::Header => self.complete_header_preparation(),
            AnalysisPreparation::PeSummary => {
                self.complete_analysis_preparation(AnalysisPage::Overview);
            }
            AnalysisPreparation::Names(waiting) => self.complete_names_preparation(waiting),
            AnalysisPreparation::Initial | AnalysisPreparation::Refresh => {}
        }
    }

    fn complete_header_preparation(&mut self) {
        if !self.open_format_extension() {
            self.complete_analysis_preparation(AnalysisPage::Overview);
        }
    }

    /// Also used when Esc returns from a symbol list whose revision expired.
    /// Only the worker may read a new revision in an interactive session.
    pub(super) fn defer_pe_summary(&mut self) -> bool {
        if !self.editor.executable().is_some_and(pe_header::is_pe)
            || self.editor.pe_summary_rows().is_some()
        {
            return false;
        }
        if self.cooperative_analysis {
            self.analysis_canceled_generation = None;
            self.analysis_preparation = Some(AnalysisPreparation::PeSummary);
            return true;
        }
        if let Err(error) = self.editor.refresh_pe_summary() {
            self.notice(error.to_string());
        }
        false
    }

    pub(super) fn complete_analysis_preparation(&mut self, page: AnalysisPage) {
        if page == AnalysisPage::Profiles {
            // A decoder that no header names is only reachable from this list.
            self.discover_extensions_once();
        }
        self.editor.refresh_raw_dos_header();
        self.editor.refresh_header_inspection();
        if page == AnalysisPage::Overview && self.defer_pe_summary() {
            return;
        }
        // A universal file with no member to read has only its member table.
        let page = if page == AnalysisPage::Overview
            && self
                .page_image(page)
                .is_some_and(portable_header::is_universal_directory)
        {
            AnalysisPage::Slices
        } else {
            page
        };
        if let Some(Dialog::Analysis(mut dialog)) = self.dialog.take() {
            self.show_prepared_analysis_page(&mut dialog, page);
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        let selected = if page == AnalysisPage::Overview {
            self.editor.executable().map_or(0, |image| {
                let cursor = self.editor.cursor();
                image
                    .dos_overlays()
                    .partition_point(|overlay| overlay.range.offset <= cursor)
            })
        } else {
            0
        };
        self.dialog = Some(Dialog::Analysis(AnalysisDialog {
            page,
            selected,
            detail_scroll: 0,
            scroll: ListScroll::default(),
            nested_scroll: ListScroll::default(),
            symbol_info: None,
            coff_auxiliary: None,
            pe_resource_order: self
                .editor
                .executable()
                .filter(|_| page == AnalysisPage::PeResources)
                .map(|image| (0..image.pe_resources().len()).collect()),
            pe_resource_addresses: false,
            pe_imports: self.pe_import_list(page),
            pe_import_picker: None,
            pe_raw_imports: None,
            symbol_table: self.symbol_table_filter(page),
            pe_exports: self.pe_export_list(page),
            help: None,
            timestamp_utc: false,
            layout: None,
            rows_origin: self
                .page_image(page)
                .filter(|_| page.has_image_rows())
                .map(Into::into),
            resource_filter_input: None,
            resource_filter_history: History::default(),
            resource_filter: ResourceMask::default(),
            resource_filter_hint: false,
            legacy_exports: None,
            field_scope: None,
            field_rows: None,
            field_edit: false,
            pe_edit: None,
            member_alert: None,
        }));
    }

    /// The current Shift+F1 and Ctrl+F1 state, or `None` for decoders that
    /// neither key changes.
    fn decoder_cycle(&self) -> Option<DecoderCycle> {
        let current = self.editor.decode_mode_override();
        if let Some(cycle) = self.decoder_cycle.filter(|cycle| cycle.applied == current) {
            return Some(cycle);
        }
        DecoderCycle::from_mode(self.editor.decode_context().mode?, current.is_some())
    }

    /// Select the decoder of `cycle` and keep the state while it applies.
    fn apply_decoder_cycle(&mut self, cycle: DecoderCycle) -> UiAction {
        let automatic = self.editor.automatic_decode_mode();
        let width = DecoderCycle::automatic_width(automatic);
        let (mode, label) = cycle.decoder(automatic, width);
        let action = self.dispatch(Command::SetDecodeMode(mode));
        self.decoder_cycle = (self.editor.decode_mode_override() == mode).then_some(DecoderCycle {
            applied: mode,
            label,
            ..cycle
        });
        action
    }

    /// Shift+F1 in Decode. HIEW 8.63 keeps the width and switches the
    /// instruction set: 16 bits decode Thumb, 32 bits ARM, and an automatic
    /// 64 Thumb, because it has no 64-bit ARM decoder. The title keeps the
    /// width.
    pub(super) fn toggle_disassembler(&mut self) -> UiAction {
        self.editor.refresh_analysis();
        let Some(cycle) = self.decoder_cycle() else {
            self.notice("Shift+F1 switches between x86 and ARM; Ctrl+A selects other decoders");
            return UiAction::Continue;
        };
        self.apply_decoder_cycle(cycle.switch())
    }

    /// The title label while a Shift+F1 or Ctrl+F1 decoder is still selected.
    pub(super) fn toggled_decoder_label(&self) -> Option<&'static str> {
        self.decoder_cycle
            .filter(|cycle| cycle.applied == self.editor.decode_mode_override())
            .and_then(|cycle| cycle.label)
    }

    /// Ctrl+F1 in Decode. As in HIEW 8.63, each press selects the next width
    /// of the instruction set, x86 16, 32 and 64 or ARM 16 and 32, and after
    /// visiting each once the automatic width returns.
    pub(super) fn cycle_bitness(&mut self) -> UiAction {
        if self.editor.mode() != ViewMode::Code {
            self.notice("Bitness selection applies in Code; Ctrl+A selects a decoder");
            return UiAction::Continue;
        }
        self.editor.refresh_analysis();
        let Some(cycle) = self.decoder_cycle() else {
            self.notice("Bitness cycling is x86 and ARM; use Ctrl+A for other decoders");
            return UiAction::Continue;
        };
        let automatic = DecoderCycle::automatic_width(self.editor.automatic_decode_mode());
        let next = cycle.step(automatic);
        let action = self.apply_decoder_cycle(next);
        if let Some(mode) = self.editor.decode_mode_override() {
            self.hint(format!("Explicit decoder: {mode}"));
        }
        action
    }

    fn analysis_count(&self, dialog: &AnalysisDialog) -> usize {
        let page = dialog.page;
        if page.is_symbols() {
            return self
                .editor
                .symbols()
                .map_or(0, |table| Self::symbol_rows(table, dialog).count());
        }
        if page == AnalysisPage::Profiles {
            return self.decode_profiles().len();
        }
        if page == AnalysisPage::PeRawImports {
            return dialog.pe_raw_imports.as_ref().map_or(0, |raw| raw.len());
        }
        if page == AnalysisPage::ElfLibraries {
            return self
                .editor
                .symbols()
                .map_or(1, |table| table.elf_library_rows().len().max(1));
        }
        if page == AnalysisPage::SymbolTable {
            return dialog
                .symbol_table
                .as_ref()
                .map_or(0, |list| list.rows().len());
        }
        self.page_image(page).map_or(0, |executable| match page {
            AnalysisPage::ElfPrograms if executable.inspection.is_some() => {
                portable_header::inspected_count(executable, "Program")
            }
            AnalysisPage::ElfSections
            | AnalysisPage::MachOSections
            | AnalysisPage::MachOSectionFlags
                if executable.inspection.is_some() =>
            {
                portable_header::inspected_count(executable, "Section")
            }
            AnalysisPage::MachOSegments | AnalysisPage::MachOSegmentFlags
                if executable.inspection.is_some() =>
            {
                portable_header::inspected_count(executable, "Segment")
            }
            AnalysisPage::LoadCommands if executable.inspection.is_some() => {
                portable_header::inspected_count(executable, "Command")
            }
            AnalysisPage::NeSegments if executable.inspection.is_some() => {
                portable_header::inspected_count(executable, "Segment")
            }
            AnalysisPage::LinearObjects if executable.inspection.is_some() => {
                portable_header::inspected_count(executable, "Object")
            }
            AnalysisPage::ElfPrograms => executable.elf_programs().len(),
            AnalysisPage::ElfSections => executable.elf_sections().len(),
            AnalysisPage::MachOSections | AnalysisPage::MachOSectionFlags => {
                executable.macho_sections().len()
            }
            AnalysisPage::MachOSegments | AnalysisPage::MachOSegmentFlags => {
                executable.macho_segments().len()
            }
            AnalysisPage::ElfLibraries | AnalysisPage::SymbolTable | AnalysisPage::MachOFlags => 0,
            AnalysisPage::Overview
            | AnalysisPage::Profiles
            | AnalysisPage::NeFlags
            | AnalysisPage::NeSelfLoader
            | AnalysisPage::LinearFlags
            | AnalysisPage::DosStubHeader
            | AnalysisPage::NeExports
            | AnalysisPage::LinearExports
            | AnalysisPage::PeRawImports
            | AnalysisPage::NetwareFlags => 0,
            AnalysisPage::NeModules => executable.ne_modules().len(),
            AnalysisPage::LinearImports => executable.linear_import_modules().len(),
            AnalysisPage::NetwareLibraries => executable
                .netware
                .as_ref()
                .map_or(0, |module| module.libraries.len()),
            AnalysisPage::Regions if executable.inspection.is_some() => {
                te_header::sections(executable).len()
            }
            AnalysisPage::Regions if pe_header::is_pe(executable) => dialog
                .pe_edit
                .as_ref()
                .and_then(pe_edit::PeEdit::sections)
                .map_or(executable.pe_sections().len(), |edit| edit.table.len()),
            AnalysisPage::Regions if te_header::is_te_or_object(executable) => {
                te_header::sections(executable).len()
            }
            AnalysisPage::TeSectionFlags => te_header::sections(executable).len(),
            AnalysisPage::Regions => executable.regions.len(),
            AnalysisPage::FileLayout => dialog
                .layout
                .as_ref()
                .map_or(0, |snapshot| snapshot.layout().ranges().len()),
            AnalysisPage::Fields => dialog.field_count(executable),
            AnalysisPage::Structures
            | AnalysisPage::PeDirectories
            | AnalysisPage::PeResources
            | AnalysisPage::PeResourceStrings
            | AnalysisPage::PeExceptions
            | AnalysisPage::NeSegments
            | AnalysisPage::LoadCommands
            | AnalysisPage::LinearObjects => dialog.structure_count(executable),
            AnalysisPage::Slices => portable_header::member_count(executable),
            AnalysisPage::Symbols | AnalysisPage::Imports | AnalysisPage::Exports => 0,
        })
    }

    pub(super) fn structure_selection(&self, dialog: &AnalysisDialog) -> Option<StructureRef> {
        let image = self.editor.executable()?;
        if dialog.page == AnalysisPage::LinearExports {
            let list = dialog.legacy_exports.as_ref()?;
            return list
                .is_current(image)
                .then(|| list.selection(image))
                .flatten();
        }
        let (index, _) = dialog.structure_rows_from(image, dialog.selected).next()?;
        image.structure_ref(index)
    }

    fn file_layout_selection(&self, dialog: &AnalysisDialog) -> Result<FileRange, String> {
        dialog
            .layout
            .as_ref()
            .ok_or_else(|| "File ranges are stale. Press G to refresh.".to_owned())?
            .checked_file_range(&self.editor, dialog.selected)
            .map_err(|error| error.to_string())
    }

    fn follow_file_layout_range(&mut self, dialog: &AnalysisDialog, mark: bool) -> bool {
        match self.file_layout_selection(dialog) {
            Ok(range) => {
                let (command, message) = if mark {
                    (
                        Command::SelectFileBlock(range),
                        "Marked the physical range for block export",
                    )
                } else {
                    (
                        Command::GotoFileTarget(range.offset),
                        "Moved to the physical range",
                    )
                };
                self.analysis_dispatch(command, message)
            }
            Err(error) => {
                self.notice(error);
                false
            }
        }
    }

    /// Follow one stored location of the selected raw import row.
    fn follow_raw_import(
        &mut self,
        dialog: &AnalysisDialog,
        location: impl Fn(&pe_raw_imports::RawImports, usize) -> Option<FileRange>,
        message: &'static str,
    ) -> bool {
        if dialog.rows_stale(self.page_image(dialog.page)) {
            self.notice(STALE_IMAGE_ROWS);
            return false;
        }
        let range = dialog
            .pe_raw_imports
            .as_ref()
            .and_then(|raw| location(raw, dialog.selected));
        let Some(range) = range else {
            self.notice("This row has no such location in the file");
            return false;
        };
        self.analysis_dispatch(Command::GotoFileTarget(range.offset), message)
    }

    /// Follow the selected row of an ELF or Mach-O header table to its stored bytes.
    fn follow_portable_row(&mut self, page: AnalysisPage, selected: usize) -> bool {
        let Some(image) = self.editor.executable() else {
            return false;
        };
        let (target, message, missing) = match page {
            AnalysisPage::ElfPrograms => (
                image
                    .elf_programs()
                    .get(selected)
                    .and_then(|row| portable_header::elf_program_target(image, row)),
                "Moved to the program header's stored offset",
                "The program header's stored offset is outside the file",
            ),
            AnalysisPage::ElfSections => (
                image
                    .elf_sections()
                    .get(selected)
                    .and_then(|row| portable_header::elf_section_target(image, row)),
                "Moved to the section's stored offset",
                "The section's stored offset is outside the file",
            ),
            AnalysisPage::MachOSections => (
                image
                    .macho_sections()
                    .get(selected)
                    .and_then(|row| portable_header::macho_section_target(image, row)),
                "Moved to the section's stored offset",
                "The section's stored offset is outside the file",
            ),
            AnalysisPage::MachOSegments => (
                image
                    .macho_segments()
                    .get(selected)
                    .and_then(|row| portable_header::macho_segment_target(image, row)),
                "Moved to the segment's stored offset",
                "The segment's stored offset is outside the file",
            ),
            _ => return false,
        };
        match target {
            Some(offset) => self.analysis_dispatch(Command::GotoFileTarget(offset), message),
            None => {
                self.notice(missing);
                false
            }
        }
    }

    /// HIEW 8.63 shows a Mach-O entry point in Decode; ELF and TE stay in Hex.
    fn goto_executable_entry(&mut self) -> bool {
        // A tolerant reading has no addresses; its entry is a checked file
        // offset (UX register HDR-05). Decode needs the checked image to
        // choose its instruction set, so a Mach-O entry stays in this mode.
        if let Some(offset) = self
            .editor
            .header_inspection()
            .and_then(|image| image.inspection.as_ref())
            .and_then(|inspection| inspection.entry)
        {
            let moved = self.analysis_dispatch(
                Command::GotoFileTarget(offset),
                "Moved to the stored entry point",
            );
            self.show_hex_message = false;
            return moved;
        }
        let decoded = self.editor.mode() == ViewMode::Code;
        let moved =
            self.analysis_dispatch(Command::GotoEntry, "Moved to the file-backed entry point");
        if moved {
            // HIEW 8.63 writes nothing on the bottom row after F5 Entry, in Hex or Decode.
            self.show_hex_message = false;
            if decoded && let Some(problem) = self.editor.entry_problem() {
                self.notice(problem);
            }
        }
        let macho = self.editor.executable().is_some_and(|image| {
            matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64)
        });
        if moved && macho {
            return self.analysis_dispatch(
                Command::SetMode(ViewMode::Code),
                "Moved to the Mach-O entry point in Decode",
            );
        }
        moved
    }

    fn analysis_dispatch(&mut self, command: Command, notice: &str) -> bool {
        match self.editor.dispatch(command) {
            Ok(Effect::PositionViewport(offset)) if self.editor.mode() == ViewMode::Hex => {
                self.top = offset.get();
                self.hex_unaligned = true;
                self.hint(notice);
                true
            }
            Ok(_) => {
                self.notice(notice);
                true
            }
            Err(error) => {
                self.notice(error.to_string());
                false
            }
        }
    }

    fn with_analysis_bindings<T>(
        &self,
        dialog: &AnalysisDialog,
        use_bindings: impl FnOnce(&[Binding<AnalysisAction>], Bar, HelpTopic) -> T,
    ) -> Option<T> {
        let own_info = dialog.pe_imports.is_some() || dialog.pe_exports.is_some();
        self.with_page_bindings(dialog, |bindings, bar, topic| {
            if !dialog.page.is_symbols() || own_info {
                return use_bindings(bindings, bar, topic);
            }
            // The symbol lists keep the keys of their header. F2 Flags of
            // Mach-O stays in the header window.
            let keys = bindings.iter().filter(|binding| !binding.is_slot(2));
            let mut keys: Vec<_> = keys.copied().collect();
            keys.insert(keys.len().min(1), SYMBOL_INFO);
            use_bindings(&keys, bar, topic)
        })
    }

    fn with_page_bindings<T>(
        &self,
        dialog: &AnalysisDialog,
        use_bindings: impl FnOnce(&[Binding<AnalysisAction>], Bar, HelpTopic) -> T,
    ) -> Option<T> {
        let page = dialog.page;
        if page == AnalysisPage::Profiles {
            return Some(use_bindings(
                &DECODER_BINDINGS,
                Bar::TwelveSlots,
                HelpTopic::Decoder,
            ));
        }
        let image = self.page_image(page)?;
        let read_only = self.editor.is_read_only();
        // A header list or the PE section editor over a header window.
        if let Some(edit) = &dialog.pe_edit
            && let Some(bindings) = edit.overlay_bindings()
        {
            return Some(use_bindings(bindings, Bar::TwelveSlots, edit.help_topic()));
        }
        // HIEW's MZ window on a file without an executable header (FK-19).
        // `page_image` gives the raw reading to the Overview page only.
        if image.is_raw_dos_header() {
            return image.dos_stub.map(|stub| {
                let mut bindings = dos_bindings(
                    DosTargets::stub(image, stub),
                    image.slice.offset,
                    DosPanel::Raw,
                    0,
                    0,
                    read_only,
                );
                // Over an MZ header that fails its checks (HDR-05), a jump is
                // gray when a word that locates its target is not valid.
                if let Some(inspection) = image.inspection.as_deref() {
                    let valid = |names: &[&str]| {
                        names
                            .iter()
                            .all(|name| inspection.valid(&format!("DOS.{name}")).is_some())
                    };
                    let [_, overlay, edit, load, entry, ..] = &mut bindings;
                    if !valid(&["e_cp", "e_cblp"]) {
                        *overlay = gray(
                            *overlay,
                            Some("The words that locate the overlay are not stored or not valid"),
                        );
                    }
                    if !valid(&["e_cparhdr"]) {
                        *load = gray(*load, Some("The header size is not stored or not valid"));
                    }
                    *entry = gray(*entry, inspection.entry_problem);
                    if inspection
                        .fields()
                        .iter()
                        .any(|field| field.bytes.contains(&None))
                    {
                        *edit = gray(
                            *edit,
                            Some("Bytes of the DOS header are past the end of the file"),
                        );
                    }
                }
                use_bindings(
                    &bindings,
                    if cfg!(target_os = "macos") {
                        Bar::TwelveSlotsWithKey(11, "C-n")
                    } else {
                        Bar::TwelveSlots
                    },
                    HelpTopic::RawDosHeader,
                )
            });
        }
        // G opens the same file range table over every header (HDR-03).
        if page == AnalysisPage::FileLayout {
            let topic = if pe_header::is_pe(image) {
                HelpTopic::PeMetadata(page)
            } else {
                HelpTopic::ExecutableMetadata(page)
            };
            return Some(use_bindings(&FILE_RANGE_BINDINGS, Bar::TwelveSlots, topic));
        }
        if page == AnalysisPage::Fields && !dialog.field_edit && uses_field_list(image) {
            let topic = if pe_header::is_pe(image) {
                HelpTopic::PeMetadata(page)
            } else {
                HelpTopic::ExecutableMetadata(page)
            };
            return Some(use_bindings(
                &field_bindings(read_only),
                Bar::TwelveSlots,
                topic,
            ));
        }
        if portable_header::is_elf(image) || portable_header::is_macho(image) {
            let topic = HelpTopic::ExecutableMetadata(page);
            // The region and universal member tables bind only Help.
            if matches!(page, AnalysisPage::Regions | AnalysisPage::Slices) {
                return Some(use_bindings(&[ANALYSIS_HELP], Bar::TwelveSlots, topic));
            }
            if page == AnalysisPage::Fields && dialog.field_edit {
                return Some(use_bindings(
                    &field_bindings(read_only),
                    Bar::TwelveSlots,
                    topic,
                ));
            }
            return Some(if portable_header::is_elf(image) {
                if page.is_portable_table() {
                    use_bindings(
                        &elf_table_bindings(
                            page,
                            read_only,
                            image.inspection.is_some(),
                            self.editor.symbols().is_some(),
                        ),
                        Bar::TwelveSlots,
                        topic,
                    )
                } else {
                    use_bindings(
                        &elf_header_bindings(image, read_only),
                        Bar::TwelveSlots,
                        topic,
                    )
                }
            } else if page.is_portable_table() {
                use_bindings(
                    &macho_table_bindings(
                        image,
                        page,
                        dialog.selected,
                        self.editor.symbols().is_some(),
                    ),
                    Bar::TwelveSlots,
                    topic,
                )
            } else {
                use_bindings(
                    &macho_header_bindings(image, read_only),
                    Bar::TwelveSlots,
                    topic,
                )
            });
        }
        if te_header::is_te_or_object(image) {
            let topic = HelpTopic::ExecutableMetadata(page);
            return Some(match page {
                AnalysisPage::Overview if image.coff_object().is_some() => {
                    use_bindings(&object_header_bindings(image), Bar::TwelveSlots, topic)
                }
                AnalysisPage::Overview => {
                    use_bindings(&te_header_bindings(image), Bar::TwelveSlots, topic)
                }
                AnalysisPage::Regions => {
                    let flags = te_header::sections(image)
                        .get(dialog.selected)
                        .is_some_and(|section| section.flags.value().is_some());
                    let [help, flags_key] = TE_OBJECT_TABLE_BINDINGS;
                    use_bindings(
                        &[
                            help,
                            flags_key.disabled_if(
                                !flags,
                                "The characteristics of this section are not stored or not valid",
                            ),
                        ],
                        Bar::TwelveSlots,
                        topic,
                    )
                }
                AnalysisPage::TeSectionFlags => {
                    use_bindings(&[ANALYSIS_HELP], Bar::TwelveSlots, topic)
                }
                _ => use_bindings(
                    &metadata_bindings(image.entry.is_some()),
                    Bar::TwelveSlots,
                    topic,
                ),
            });
        }
        if page == AnalysisPage::Fields && (image.dos.is_some() || image.netware.is_some()) {
            let topic = if image.netware.is_some() {
                HelpTopic::NetwareHeader
            } else {
                HelpTopic::DosHeader
            };
            return Some(use_bindings(
                &field_bindings(self.editor.is_read_only()),
                Bar::TwelveSlots,
                topic,
            ));
        }
        if page == AnalysisPage::DosStubHeader {
            return image.dos_stub.map(|stub| {
                use_bindings(
                    &dos_bindings(
                        DosTargets::stub(image, stub),
                        image.slice.offset,
                        DosPanel::Stub,
                        0,
                        0,
                        self.editor.is_read_only(),
                    ),
                    Bar::TwelveSlots,
                    HelpTopic::DosHeader,
                )
            });
        }
        // ObjTbl over a tolerant PE reading lists the stored headers; F2 shows
        // the selected section's flags when they are valid (HDR-05).
        if pe_header::is_pe(image) && image.inspection.is_some() && page != AnalysisPage::Overview {
            let topic = HelpTopic::PeSections;
            if page != AnalysisPage::Regions {
                return Some(use_bindings(&[ANALYSIS_HELP], Bar::TwelveSlots, topic));
            }
            let flags = te_header::sections(image)
                .get(dialog.selected)
                .is_some_and(|section| section.flags.value().is_some());
            let [help, flags_key] = TE_OBJECT_TABLE_BINDINGS;
            return Some(use_bindings(
                &[
                    help,
                    flags_key.disabled_if(
                        !flags,
                        "The characteristics of this section are not stored or not valid",
                    ),
                ],
                Bar::TwelveSlots,
                topic,
            ));
        }
        if pe_header::is_pe(image) {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &pe_summary_bindings(
                        image,
                        self.editor.pe_summary_rows().and_then(Result::ok),
                        read_only,
                    ),
                    Bar::TwelveSlots,
                    HelpTopic::PeHeader,
                )),
                AnalysisPage::Regions => Some(use_bindings(
                    &self.pe_section_bindings(dialog, image),
                    Bar::TwelveSlots,
                    HelpTopic::PeSections,
                )),
                AnalysisPage::PeRawImports => Some(use_bindings(
                    &pe_raw_import_bindings(
                        dialog
                            .pe_raw_imports
                            .as_ref()
                            .is_some_and(|raw| raw.name(dialog.selected).is_some()),
                    ),
                    Bar::TwelveSlots,
                    HelpTopic::PeRawImports,
                )),
                AnalysisPage::PeExceptions => Some(use_bindings(
                    &pe_exception_bindings(image, dialog.selected),
                    Bar::TwelveSlots,
                    HelpTopic::PeExceptions,
                )),
                AnalysisPage::PeDirectories => Some(use_bindings(
                    &pe_directories::bindings(read_only),
                    Bar::TwelveSlots,
                    HelpTopic::PeDirectories,
                )),
                AnalysisPage::PeResources => Some(use_bindings(
                    &pe_resource_bindings(
                        !dialog.rows_stale(Some(image))
                            && dialog.selected_pe_resource(image).is_some_and(|resource| {
                                image.records[resource.record_index].target.is_some()
                            }),
                    ),
                    Bar::TwelveSlots,
                    HelpTopic::PeResources,
                )),
                AnalysisPage::PeResourceStrings => Some(use_bindings(
                    &pe_resource_string_bindings(dialog.resource_filter_hint),
                    Bar::TwelveSlots,
                    HelpTopic::PeResourceStrings,
                )),
                AnalysisPage::Imports => Some(use_bindings(
                    &pe_import_bindings(
                        dialog
                            .pe_imports
                            .as_ref()
                            .and_then(|list| list.library())
                            .is_some(),
                        self.symbol_index(dialog).is_some_and(|index| {
                            self.editor.symbols().is_some_and(|table| {
                                matches!(table.entries[index].target, SymbolTarget::ImportSlot(_))
                            })
                        }),
                        !dialog.rows_stale(Some(image))
                            && matches!(
                                self.editor.decode_context().mode,
                                Some(DecodeMode::X86_32 | DecodeMode::X86_64)
                            )
                            && dialog
                                .pe_imports
                                .as_ref()
                                .is_some_and(|list| list.can_refer_any()),
                    ),
                    Bar::TwelveSlots,
                    HelpTopic::PeImports,
                )),
                AnalysisPage::Exports => Some(use_bindings(
                    PE_EXPORT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::PeExports,
                )),
                AnalysisPage::Fields
                | AnalysisPage::FileLayout
                | AnalysisPage::Structures
                | AnalysisPage::Slices
                | AnalysisPage::Symbols => Some(use_bindings(
                    &metadata_bindings(image.entry.is_some()),
                    Bar::TwelveSlots,
                    HelpTopic::PeMetadata(page),
                )),
                _ => None,
            };
        }
        // A tolerant LE/LX reading (HDR-05) keeps HIEW's keys; those that
        // need the checked image are gray.
        if linear_header::is_linear(image) && image.inspection.is_some() {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &linear_inspection_bindings(image),
                    Bar::TwelveSlots,
                    HelpTopic::LinearHeader,
                )),
                AnalysisPage::LinearObjects => Some(use_bindings(
                    LINEAR_OBJECT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::LinearObjects,
                )),
                AnalysisPage::LinearFlags => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyFlags,
                )),
                _ => None,
            };
        }
        if linear_header::is_linear(image) {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &linear_summary_bindings(image, read_only),
                    Bar::TwelveSlots,
                    HelpTopic::LinearHeader,
                )),
                AnalysisPage::LinearFlags => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyFlags,
                )),
                AnalysisPage::LinearImports => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyModules { raw_record: true },
                )),
                AnalysisPage::LinearObjects => Some(use_bindings(
                    LINEAR_OBJECT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::LinearObjects,
                )),
                AnalysisPage::LinearExports => Some(use_bindings(
                    LEGACY_EXPORT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::LinearExports,
                )),
                _ => None,
            };
        }
        // A tolerant NE reading (HDR-05) keeps HIEW's keys; those that need
        // the checked image are gray.
        if image.format == BinaryFormat::Ne && image.inspection.is_some() {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &ne_inspection_bindings(image),
                    Bar::TwelveSlots,
                    HelpTopic::NeHeader,
                )),
                AnalysisPage::NeSegments => Some(use_bindings(
                    NE_SEGMENT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::NeSegments,
                )),
                AnalysisPage::NeFlags => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyFlags,
                )),
                _ => None,
            };
        }
        if let Some(ne) = image.ne {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &ne_bindings(ne, read_only),
                    Bar::TwelveSlots,
                    HelpTopic::NeHeader,
                )),
                AnalysisPage::NeSegments => Some(use_bindings(
                    NE_SEGMENT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::NeSegments,
                )),
                AnalysisPage::NeExports => Some(use_bindings(
                    LEGACY_EXPORT_BINDINGS,
                    Bar::TwelveSlots,
                    HelpTopic::NeExports,
                )),
                AnalysisPage::NeFlags => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyFlags,
                )),
                AnalysisPage::NeModules => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyModules { raw_record: false },
                )),
                AnalysisPage::NeSelfLoader => ne.self_loader.map(|loader| {
                    use_bindings(
                        &ne_loader_bindings(loader),
                        Bar::TwelveSlots,
                        HelpTopic::NeSelfLoader,
                    )
                }),
                _ => None,
            };
        }
        // A tolerant NetWare reading (HDR-05) keeps HIEW's keys; those that
        // need the checked image are gray.
        if netware_header::is_netware(image) && image.inspection.is_some() {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &netware_inspection_bindings(image),
                    Bar::TwelveSlots,
                    HelpTopic::NetwareHeader,
                )),
                AnalysisPage::NetwareFlags => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyFlags,
                )),
                _ => None,
            };
        }
        if let Some(module) = &image.netware {
            return match page {
                AnalysisPage::Overview => Some(use_bindings(
                    &netware_bindings(module, self.editor.is_read_only()),
                    Bar::TwelveSlots,
                    HelpTopic::NetwareHeader,
                )),
                AnalysisPage::NetwareFlags => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyFlags,
                )),
                AnalysisPage::NetwareLibraries => Some(use_bindings(
                    &[ANALYSIS_HELP],
                    Bar::TwelveSlots,
                    HelpTopic::LegacyModules { raw_record: false },
                )),
                _ => None,
            };
        }
        // Hiewbie's window for the explicit DOS COM interpretation (COM-01).
        if image.format == BinaryFormat::Com {
            return (page == AnalysisPage::Overview).then(|| {
                use_bindings(
                    &[
                        ANALYSIS_HELP,
                        Binding::new(5, "Entry", AnalysisAction::Entry)
                            .documented("Go to the program at PSP:0100, file offset 0")
                            .disabled_if(image.entry.is_none(), "The program has no stored bytes"),
                    ],
                    Bar::TwelveSlots,
                    HelpTopic::DosCom,
                )
            });
        }
        if page != AnalysisPage::Overview {
            return None;
        }
        image.dos.map(|dos| {
            let overlays = image.dos_overlays();
            let selected = dialog.selected.min(overlays.len());
            let (dos, offset) = if selected == 0 {
                (dos, image.slice.offset)
            } else {
                (
                    overlays[selected - 1].header,
                    overlays[selected - 1].range.offset,
                )
            };
            use_bindings(
                &dos_bindings(
                    DosTargets::checked(dos),
                    offset,
                    DosPanel::Root,
                    selected,
                    overlays.len(),
                    self.editor.is_read_only(),
                ),
                if cfg!(target_os = "macos") {
                    Bar::TwelveSlotsWithKey(11, "C-n")
                } else {
                    Bar::TwelveSlots
                },
                HelpTopic::DosHeader,
            )
        })
    }

    /// Whether strict parsing keeps a DOS program for a file whose newer
    /// header it refused, while F8 shows that header's tolerant reading
    /// (HDR-05). H, T, N and G open the program's own pages.
    fn has_program_behind(&self) -> bool {
        self.editor.header_inspection().is_some() && self.editor.executable().is_some()
    }

    fn pe_section_bindings(
        &self,
        dialog: &AnalysisDialog,
        image: &Executable,
    ) -> [Binding<AnalysisAction>; 11] {
        let read_only = self.editor.is_read_only();
        let selected = dialog.selected;
        if let Some(edit) = dialog.pe_edit.as_ref().and_then(pe_edit::PeEdit::sections) {
            return pe_edit::section_bindings(
                edit.row(selected),
                selected,
                edit.table.len(),
                edit.is_touched(),
                read_only,
            );
        }
        let sections = image.pe_sections();
        let row = sections.get(selected).map(|section| pe_edit::SectionRow {
            rva: u32::try_from(section.rva.get()).unwrap_or(u32::MAX),
            offset: u32::try_from(section.raw_offset.get()).unwrap_or(u32::MAX),
            flags: section.characteristics,
        });
        pe_edit::section_bindings(row, selected, sections.len(), false, read_only)
    }

    pub(super) fn render_analysis_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) {
        // As under HIEW's alerts, no function key works under Info.
        if dialog.symbol_info.is_some() {
            let none: &[Binding<AnalysisAction>] = &[];
            modal_keys::render(frame, area, none, Bar::TwelveSlots);
            return;
        }
        if dialog.pe_import_picker.is_some() || dialog.coff_auxiliary.is_some() {
            let bindings = if self.held_modifiers.is_empty() {
                NESTED_LIST_BINDINGS
            } else {
                &[]
            };
            modal_keys::render(frame, area, bindings, Bar::TwelveSlots);
            return;
        }
        if dialog.has_filter_prompt() {
            let bindings = if self.held_modifiers.is_empty() && dialog.paste_limit().is_some() {
                modal_keys::HELP_KEYS
            } else {
                &[]
            };
            modal_keys::render(frame, area, bindings, Bar::TwelveSlots);
            return;
        }
        if self
            .with_analysis_bindings(dialog, |bindings, bar, _| {
                modal_keys::render(frame, area, bindings, bar)
            })
            .is_none()
        {
            let has_entry = self
                .editor
                .executable()
                .is_some_and(|image| image.entry.is_some());
            let bindings = metadata_bindings(has_entry);
            modal_keys::render(frame, area, &bindings, Bar::TwelveSlots);
        }
    }

    fn show_prepared_analysis_page(
        &mut self,
        dialog: &mut AnalysisDialog,
        page: AnalysisPage,
    ) -> bool {
        if matches!(page, AnalysisPage::NeExports | AnalysisPage::LinearExports) {
            let Some(list) = self
                .editor
                .executable()
                .and_then(|image| legacy_exports::ExportList::new(image, self.editor.cursor()))
            else {
                return false;
            };
            dialog.legacy_exports = Some(Box::new(list));
        }
        let empty_name_list = self.page_image(page).is_none_or(|image| match page {
            AnalysisPage::NeModules => image.ne_modules().is_empty(),
            AnalysisPage::LinearImports => image.linear_import_modules().is_empty(),
            AnalysisPage::NetwareLibraries => image
                .netware
                .as_ref()
                .is_none_or(|module| module.libraries.is_empty()),
            _ => false,
        });
        if empty_name_list {
            return false;
        }
        if page == AnalysisPage::DosStubHeader
            && self
                .page_image(page)
                .is_none_or(|image| image.dos_stub.is_none())
        {
            self.notice("No valid DOS stub header is available");
            return false;
        }
        // A changed directory keeps its row selected.
        let directory =
            (page == AnalysisPage::PeDirectories && dialog.page == page).then_some(dialog.selected);
        dialog.show_page(page, self.page_image(page));
        let cursor = self.editor.cursor();
        // A tolerant reading maps no rows to the file, so its tables start
        // at the first row; a DOS program behind one has no rows of its own.
        dialog.selected = self
            .page_image(page)
            .filter(|image| image.inspection.is_none())
            .and_then(|image| match page {
                AnalysisPage::LinearObjects => linear_header::current_object(image, cursor),
                AnalysisPage::NeSegments => ne_header::current_segment(image, cursor),
                AnalysisPage::ElfPrograms => portable_header::current_elf_program(image, cursor),
                AnalysisPage::ElfSections => portable_header::current_elf_section(image, cursor),
                AnalysisPage::MachOSections => {
                    portable_header::current_macho_section(image, cursor)
                }
                AnalysisPage::MachOSegments => {
                    portable_header::current_macho_segment(image, cursor)
                }
                AnalysisPage::Regions if pe_header::is_pe(image) => {
                    pe_header::current_section(image, cursor)
                }
                AnalysisPage::Regions if te_header::is_te_or_object(image) => {
                    te_header::current_section(image, cursor)
                }
                AnalysisPage::Regions => image
                    .regions
                    .iter()
                    .position(|region| region.file.contains(cursor)),
                AnalysisPage::PeDirectories => {
                    directory.filter(|&row| row < image.pe_directories().count())
                }
                _ => None,
            })
            .unwrap_or(0);
        if page == AnalysisPage::PeResourceStrings {
            dialog.resource_filter = ResourceMask::default();
            dialog.resource_filter_hint = false;
        }
        dialog.symbol_table = self.symbol_table_filter(page);
        if page.is_symbols() {
            dialog.pe_imports = self.pe_import_list(page);
            dialog.pe_exports = self.pe_export_list(page);
        }
        true
    }

    fn run_analysis_binding(
        &mut self,
        dialog: &mut AnalysisDialog,
        command: AnalysisAction,
    ) -> bool {
        match command {
            AnalysisAction::Help => {
                // The coverage notes are no longer part of the ELF, Mach-O
                // and TE header bodies, and a low window of a DOS program has
                // no room for all of them.
                let notes: Vec<String> = self
                    .editor
                    .executable()
                    .filter(|image| {
                        dialog.page == AnalysisPage::Overview
                            && (portable_header::is_elf(image)
                                || portable_header::is_macho(image)
                                || te_header::is_te_or_object(image)
                                || image.dos.is_some())
                    })
                    .map(|image| image.notes.iter().map(|note| escaped_text(note)).collect())
                    .unwrap_or_default();
                let raw = self.editor.executable().is_none()
                    && self.editor.raw_dos_header().is_some()
                    && dialog.page == AnalysisPage::Overview;
                let failed_mz = self.editor.executable().is_none()
                    && self
                        .editor
                        .header_inspection()
                        .is_some_and(Executable::is_raw_dos_header)
                    && dialog.page == AnalysisPage::Overview;
                // The decoder chooser lists each decoder's engine in Help.
                let (heading, notes) = if dialog.page == AnalysisPage::Profiles {
                    ("Decoder engines", self.decoder_engines())
                } else if raw {
                    ("Raw MZ reading", RAW_MZ_NOTES.map(str::to_owned).to_vec())
                } else if failed_mz {
                    ("Header checks", FAILED_MZ_NOTES.map(str::to_owned).to_vec())
                } else {
                    ("Coverage notes", notes)
                };
                dialog.help = self.with_analysis_bindings(dialog, |bindings, _, topic| {
                    Help::new(topic)
                        .with_notes(heading.to_owned(), &notes)
                        .with_bindings(bindings)
                });
            }
            AnalysisAction::Header => {
                if let Some(offset) = self
                    .page_image(AnalysisPage::Overview)
                    .filter(|image| pe_header::is_pe(image))
                    .and_then(pe_header::header_address)
                {
                    return self.analysis_dispatch(
                        Command::GotoFileTarget(super::FileOffset::new(offset)),
                        "Moved to the PE signature",
                    );
                }
                if let Some(offset) = self
                    .page_image(AnalysisPage::Overview)
                    .filter(|image| portable_header::is_macho(image))
                    .map(|image| image.slice.offset)
                {
                    return self.analysis_dispatch(
                        Command::GotoFileTarget(offset),
                        "Moved to the Mach-O header",
                    );
                }
            }
            AnalysisAction::EditTableRow => {
                let scope = self
                    .editor
                    .executable()
                    .and_then(|image| match dialog.page {
                        AnalysisPage::ElfPrograms => image
                            .elf_programs()
                            .get(dialog.selected)
                            .map(|row| FieldScope::ElfProgram(row.index)),
                        AnalysisPage::ElfSections => image
                            .elf_sections()
                            .get(dialog.selected)
                            .map(|row| FieldScope::ElfSection(row.index)),
                        _ => None,
                    });
                if let Some(scope) = scope {
                    dialog.show_field_page(Some(scope), true, self.editor.executable());
                    if self.analysis_count(dialog) == 0 {
                        self.notice("No editable numeric fields are available for this header");
                    }
                }
            }
            AnalysisAction::RowFlags(page) => {
                if self.analysis_count(dialog) > 0 {
                    dialog.page = page;
                }
            }
            AnalysisAction::MarkFileRange => {
                if self.analysis_count(dialog) > 0 {
                    return self.follow_file_layout_range(dialog, true);
                }
            }
            AnalysisAction::Decoder(setting) => self.change_decoder_setting(dialog, setting),
            AnalysisAction::PeEdit(action) => self.run_pe_action(dialog, action),
            AnalysisAction::ElfSectionLink | AnalysisAction::ElfSectionInfo => {
                let link = matches!(command, AnalysisAction::ElfSectionLink);
                let target = self.editor.executable().and_then(|image| {
                    let row = image.elf_sections().get(dialog.selected)?;
                    let index = if link { row.link } else { row.info };
                    Some((
                        index,
                        portable_header::elf_section_row(image, u64::from(index)),
                    ))
                });
                match target {
                    Some((_, Some(row))) => dialog.selected = row,
                    Some((index, None)) => {
                        self.notice(format!("Section {index} is not in the section table"))
                    }
                    None => {}
                }
            }
            AnalysisAction::Entry => {
                if self.editor.mode() == ViewMode::Hex
                    && let Some(offset) = self
                        .editor
                        .executable()
                        .and_then(ne_header::stored_iterated_entry)
                {
                    return self.analysis_dispatch(
                        Command::GotoFileTarget(offset),
                        "Moved to the stored NE entry position",
                    );
                }
                return self.goto_executable_entry();
            }
            AnalysisAction::DosOverlay(index) => {
                dialog.selected = index;
            }
            // HIEW 8.63 stays in the summary of a header without directories.
            AnalysisAction::Page(AnalysisPage::PeDirectories)
                if self
                    .editor
                    .executable()
                    .is_some_and(|image| image.pe_directories().next().is_none()) => {}
            AnalysisAction::Page(page) => {
                if self.cooperative_analysis
                    && self
                        .editor
                        .analysis_preparation_needed(page.needs_symbols())
                {
                    self.analysis_canceled_generation = None;
                    self.analysis_preparation = Some(AnalysisPreparation::Page(page));
                    return false;
                }
                if page.needs_symbols() && !self.cooperative_analysis {
                    self.editor.refresh_symbols();
                }
                self.show_prepared_analysis_page(dialog, page);
            }
            AnalysisAction::Tls => {
                if let Some(selection) = self.editor.executable().and_then(pe_tls_callback) {
                    return self.analysis_dispatch(
                        Command::GotoStructure(selection),
                        "Moved to the first stored TLS callback",
                    );
                }
            }
            AnalysisAction::SortLegacyExports(sort) => {
                if let (Some(list), Some(image)) =
                    (&mut dialog.legacy_exports, self.editor.executable())
                {
                    list.sort(image, sort);
                }
            }
            AnalysisAction::FilterLegacyExports => {
                if let Some(list) = &mut dialog.legacy_exports {
                    list.open_filter();
                }
            }
            AnalysisAction::SortPeResources(sort) => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(image) = self.editor.executable() {
                    dialog.sort_pe_resources(image, sort);
                    dialog.detail_scroll = 0;
                }
            }
            AnalysisAction::ResourceFilter => {
                dialog.resource_filter_input =
                    Some(Box::new(TextField::filter(dialog.resource_filter.source())));
            }
            AnalysisAction::PeDirectoryTarget => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(selection) = self.structure_selection(dialog) {
                    return self.analysis_dispatch(
                        Command::GotoStructureInHex(selection),
                        "Moved to the directory target in Hex",
                    );
                }
            }
            AnalysisAction::PeExceptionLink(link) => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(record) = self.editor.executable().and_then(|image| {
                    let row = image.pe_exceptions().get(dialog.selected)?;
                    image.structure_ref(link.record(image, row)?)
                }) {
                    return match link {
                        pe_exceptions::Link::Handler => self.analysis_dispatch(
                            Command::GotoStructure(record),
                            "Moved to the exception handler",
                        ),
                        pe_exceptions::Link::Unwind => self.analysis_dispatch(
                            Command::GotoStructureRecord(record),
                            "Moved to the unwind record",
                        ),
                    };
                }
            }
            AnalysisAction::SymbolInfo => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if dialog.page == AnalysisPage::PeDirectories {
                    dialog.symbol_info = self
                        .page_image(dialog.page)
                        .and_then(|image| pe_directories::info(image, dialog.selected));
                } else {
                    self.editor.refresh_symbols();
                    dialog.symbol_info = self.symbol_info(dialog);
                }
            }
            AnalysisAction::PeImportPicker(kind) => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else {
                    self.editor.refresh_symbols();
                    let mut picker = PeImportPicker { kind, selected: 0 };
                    let entries = self
                        .editor
                        .symbols()
                        .map_or_else(Vec::new, |table| picker.entries(table));
                    let library = dialog.pe_imports.as_ref().and_then(|list| list.library());
                    picker.selected = entries
                        .iter()
                        .position(|&(index, _)| Some(index) == library)
                        .unwrap_or(0);
                    // HIEW opens no window without descriptors.
                    if !entries.is_empty() {
                        dialog.nested_scroll = ListScroll::default();
                        dialog.pe_import_picker = Some(picker);
                    }
                }
            }
            AnalysisAction::PeClearImportLibrary => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(list) = &mut dialog.pe_imports
                    && let Some(table) = self.editor.symbols()
                {
                    list.select_library(table, None);
                    dialog.selected = 0;
                    dialog.detail_scroll = 0;
                }
            }
            AnalysisAction::PeRawImports => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                    return false;
                }
                match self.editor.pe_raw_imports() {
                    Ok(rows) if rows.is_empty() => self.notice("The image has no import tables"),
                    Ok(rows) => {
                        let index = self.symbol_index(dialog);
                        let raw = pe_raw_imports::RawImports::new(
                            rows,
                            dialog.pe_imports.take(),
                            dialog.selected,
                        );
                        let selected = raw.position(
                            index.and_then(|index| self.editor.symbols()?.entries.get(index)),
                        );
                        dialog.show_page(AnalysisPage::PeRawImports, self.editor.executable());
                        dialog.pe_raw_imports = Some(Box::new(raw));
                        dialog.selected = selected;
                    }
                    Err(error) => self.notice(error.to_string()),
                }
            }
            AnalysisAction::PeRawImportName => {
                return self.follow_raw_import(
                    dialog,
                    pe_raw_imports::RawImports::name,
                    "Moved to the stored name",
                );
            }
            AnalysisAction::SortPeImports(sort) => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(list) = &mut dialog.pe_imports
                    && let Some(table) = self.editor.symbols()
                {
                    list.sort(table, sort);
                    dialog.selected = 0;
                    dialog.detail_scroll = 0;
                }
            }
            AnalysisAction::FilterPeImports(field) => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(list) = &mut dialog.pe_imports
                    && let Some(table) = self.editor.symbols()
                {
                    list.open_filter(table, field);
                }
            }
            AnalysisAction::ReferPeImport => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(index) = self.symbol_index(dialog) {
                    match self.editor.find_pe_import_references(index) {
                        Ok(()) => {
                            self.scan_position = self.editor.reference_scan_position();
                            return true;
                        }
                        Err(error) => self.notice(error.to_string()),
                    }
                }
            }
            AnalysisAction::ReferAnyPeImport => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else {
                    match self.editor.find_any_pe_import_references() {
                        Ok(()) => {
                            self.scan_position = self.editor.reference_scan_position();
                            return true;
                        }
                        Err(error) => self.notice(error.to_string()),
                    }
                }
            }
            AnalysisAction::SortPeExports(sort) => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(list) = &mut dialog.pe_exports
                    && let Some(table) = self.editor.symbols()
                {
                    dialog.selected = list.sort(table, dialog.selected, sort);
                    dialog.detail_scroll = 0;
                }
            }
            AnalysisAction::FilterPeExports => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(list) = &mut dialog.pe_exports {
                    list.open_filter();
                }
            }
            AnalysisAction::UndecorateExports => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(table) = self.editor.symbols()
                    && let Some(list) = &mut dialog.pe_exports
                {
                    dialog.selected = list.undecorate(table, dialog.selected);
                    self.undecorated_exports = list.undecorated();
                }
            }
            AnalysisAction::FilterSymbolTable => {
                if dialog.rows_stale(self.page_image(dialog.page)) {
                    self.notice(STALE_IMAGE_ROWS);
                } else if let Some(list) = &mut dialog.symbol_table {
                    list.open_filter();
                }
            }
            AnalysisAction::Timestamp => dialog.timestamp_utc = !dialog.timestamp_utc,
            AnalysisAction::Follow(command, notice) => {
                return self.analysis_dispatch(command, notice);
            }

            AnalysisAction::NoOp
            | AnalysisAction::Unavailable
            | AnalysisAction::EditField
            | AnalysisAction::StorePeResource => {}
        }
        false
    }

    fn open_header_field_prompt(&mut self, dialog: AnalysisDialog) {
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if dialog.rows_stale(self.page_image(dialog.page)) {
            self.notice(STALE_IMAGE_ROWS);
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        let Some(index) = dialog.field_index(dialog.selected) else {
            self.notice("No header field is selected");
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        };
        let target = match self.editor.header_field_target(index) {
            Ok(target) => target,
            Err(error) => {
                self.notice(error.to_string());
                self.dialog = Some(Dialog::Analysis(dialog));
                return;
            }
        };
        let Some(name) = self
            .editor
            .executable()
            .and_then(|image| image.header_field(index))
            .map(|field| field.name.to_owned())
        else {
            self.notice(STALE_IMAGE_ROWS);
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        };
        let value = format!(
            "{:0width$X}",
            target.expected,
            width = target.width.bytes() * 2
        );
        let mut input = Field::new(value.chars().collect());
        input.replace_on_next_input();
        self.dialog = Some(Dialog::Input(InputDialog {
            kind: PromptKind::HeaderField,
            analysis_origin: Some(Box::new(dialog)),
            input,
            history: None,
            help: None,
            error: None,
            alert: None,
            header_field: Some(HeaderFieldPrompt {
                target,
                name,
                preview: None,
            }),
        }));
    }

    pub(super) fn analysis_key(&mut self, mut dialog: AnalysisDialog, key: KeyEvent) {
        if self.cooperative_analysis && self.editor.analysis_preparation_needed(false) {
            self.analysis_canceled_generation = None;
            self.analysis_preparation = Some(AnalysisPreparation::Page(dialog.page));
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        self.editor.refresh_analysis();
        self.editor.refresh_raw_dos_header();
        self.editor.refresh_header_inspection();
        let Some(key) = Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        };
        // Any key closes HIEW's member alert; Enter then reads the member.
        if matches!(dialog.member_alert, Some(MemberAlert::Showing(_))) {
            dialog.member_alert = Some(MemberAlert::Closed);
            self.analysis_key(dialog, KeyEvent::from(KeyCode::Enter));
            return;
        }
        if let Some(info) = dialog.symbol_info.take() {
            dialog.symbol_info = info.key(key);
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        match self.pe_edit_key(&mut dialog, key) {
            pe_edit::Flow::Pass => {}
            pe_edit::Flow::Keep => {
                self.dialog = Some(Dialog::Analysis(dialog));
                return;
            }
            pe_edit::Flow::Close => return,
            pe_edit::Flow::Checksum => {
                self.open_list_checksum(dialog);
                return;
            }
        }
        if let Some(selected) = dialog.coff_auxiliary {
            self.coff_auxiliary_key(dialog, key, selected);
            return;
        }
        if let Some(picker) = dialog.pe_import_picker {
            self.pe_import_picker_key(dialog, key, picker);
            return;
        }
        let current = !dialog.rows_stale(self.page_image(dialog.page));
        if current
            && dialog
                .wildcard_filter()
                .and_then(FilterInput::paste_limit)
                .is_some()
            && modal_keys::action(modal_keys::HELP_KEYS, key).is_some()
        {
            dialog.help = Some(Help::new(HelpTopic::SymbolFilter));
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if let Some(list) = &mut dialog.pe_imports
            && list.filter().is_some()
        {
            if current && let Some(table) = self.editor.symbols() {
                if let Some(selected) = list.filter_key(table, dialog.selected, key) {
                    dialog.selected = selected;
                    dialog.detail_scroll = 0;
                }
            } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                list.close_filter();
            } else {
                self.notice(STALE_IMAGE_ROWS);
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if let Some(list) = &mut dialog.pe_exports
            && list.filter().is_some()
        {
            if current && let Some(table) = self.editor.symbols() {
                let selected = list.filter_key(table, dialog.selected, key);
                if selected != dialog.selected {
                    dialog.selected = selected;
                    dialog.detail_scroll = 0;
                }
            } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                list.close_filter();
            } else {
                self.notice(STALE_IMAGE_ROWS);
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if let Some(list) = &mut dialog.symbol_table
            && list.filter().is_some()
        {
            if current && let Some(table) = self.editor.symbols() {
                dialog.selected = list.filter_key(table, dialog.selected, key);
            } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
                list.close_filter();
            } else {
                self.notice(STALE_IMAGE_ROWS);
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if let Some(mut input) = dialog.resource_filter_input.take() {
            if input.history_key(key, &dialog.resource_filter_history) {
                dialog.resource_filter_input = Some(input);
            } else if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
                dialog.help = Some(Help::new(HelpTopic::PeResourceFilter));
                dialog.resource_filter_input = Some(input);
            } else if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                input.remember(&mut dialog.resource_filter_history);
                dialog.resource_filter = ResourceMask::new(input.text());
                dialog.selected = 0;
                dialog.detail_scroll = 0;
            } else if key.code != KeyCode::Esc && !is_control_char(key, 'c') {
                if let Err(error) = input.edit(key) {
                    self.notice(error);
                }
                dialog.resource_filter_input = Some(input);
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if dialog.page == AnalysisPage::PeResourceStrings {
            dialog.resource_filter_hint = true;
        }
        if matches!(
            dialog.page,
            AnalysisPage::NeExports | AnalysisPage::LinearExports
        ) {
            self.legacy_export_key(dialog, key);
            return;
        }
        let dos_overview = dialog.page == AnalysisPage::Overview
            && self
                .page_image(AnalysisPage::Overview)
                .is_some_and(|image| image.dos.is_some());
        let key = if cfg!(target_os = "macos")
            && dos_overview
            && key.modifiers == KeyModifiers::CONTROL
            && is_control_char(key, 'n')
        {
            KeyEvent::new(KeyCode::F(11), KeyModifiers::NONE)
        } else {
            key
        };
        let is_pe = self.editor.executable().is_some_and(pe_header::is_pe);
        let inspected = self.editor.header_inspection().is_some();
        let is_te = self
            .editor
            .executable()
            .is_some_and(te_header::is_te_or_object)
            || (inspected
                && self
                    .editor
                    .header_inspection()
                    .is_some_and(te_header::is_te));
        let inspected_pe = inspected
            && self
                .editor
                .header_inspection()
                .is_some_and(pe_header::is_pe);
        let is_linear = self
            .editor
            .executable()
            .is_some_and(linear_header::is_linear);
        let linear_window = self
            .page_image(AnalysisPage::Overview)
            .is_some_and(linear_header::is_linear);
        // HIEW 8.63 returns from an ELF, Mach-O, or TE table to the header.
        let is_portable = is_te
            || (inspected
                && self.editor.header_inspection().is_some_and(|image| {
                    portable_header::is_elf(image) || portable_header::is_macho(image)
                }))
            || self.editor.executable().is_some_and(|image| {
                matches!(
                    image.format,
                    BinaryFormat::Elf32
                        | BinaryFormat::Elf64
                        | BinaryFormat::MachO32
                        | BinaryFormat::MachO64
                        | BinaryFormat::Te32
                        | BinaryFormat::Te64
                        | BinaryFormat::TeUnknown
                )
            });
        if (key.code == KeyCode::Esc || is_control_char(key, 'c'))
            && let Some(table) = dialog.page.flag_table()
        {
            dialog.page = table;
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if (key.code == KeyCode::Esc || is_control_char(key, 'c'))
            && dialog.page == AnalysisPage::PeRawImports
        {
            dialog.close_raw_imports(self.editor.executable());
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        let raw = self.editor.executable().is_none() && self.editor.raw_dos_header().is_some();
        // A universal file with no member to read has no header to return to.
        let directory = self
            .page_image(dialog.page)
            .is_some_and(portable_header::is_universal_directory);
        if (key.code == KeyCode::Esc || is_control_char(key, 'c')) && directory {
            self.hint("Dialog canceled");
            return;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            // HIEW 8.63 closes the PE OldHdr panel to the view, as it does for LE and LX.
            if ((is_pe || inspected_pe || is_portable)
                && !matches!(
                    dialog.page,
                    AnalysisPage::Overview | AnalysisPage::Profiles | AnalysisPage::DosStubHeader
                ))
                || matches!(
                    dialog.page,
                    AnalysisPage::NeSegments
                        | AnalysisPage::NeFlags
                        | AnalysisPage::NeSelfLoader
                        | AnalysisPage::NeModules
                        | AnalysisPage::NetwareFlags
                        | AnalysisPage::NetwareLibraries
                )
                || (linear_window
                    && matches!(
                        dialog.page,
                        AnalysisPage::LinearFlags
                            | AnalysisPage::LinearObjects
                            | AnalysisPage::LinearImports
                    ))
            {
                if !self.defer_pe_summary() {
                    dialog.show_page(AnalysisPage::Overview, self.editor.executable());
                }
                self.dialog = Some(Dialog::Analysis(dialog));
            } else if is_pe && self.editor.is_editing() && self.editor.document().is_dirty() {
                // The view takes F9 and Escape again.
                self.notice("Header changes staged | F9 saves | Esc discards");
            } else {
                self.hint("Dialog canceled");
            }
            return;
        }
        if is_pe
            && dialog.page == AnalysisPage::Overview
            && matches!(
                (key.code, key.modifiers),
                (KeyCode::Char('c' | 'C'), KeyModifiers::NONE)
                    | (KeyCode::Char('k' | 'K'), KeyModifiers::ALT)
            )
        {
            if matches!(
                self.editor.dispatch(Command::PreviewPeChecksum),
                Ok(Effect::PreviewPeChecksum)
            ) {
                self.open_checksum(Some(dialog));
            } else {
                self.dialog = Some(Dialog::Analysis(dialog));
            }
            return;
        }
        if let Some(command) = self
            .with_analysis_bindings(&dialog, |bindings, _, _| modal_keys::action(bindings, key))
            .flatten()
        {
            let close = match command {
                Ok(AnalysisAction::StorePeResource) => {
                    self.open_pe_resource_store(dialog);
                    return;
                }
                Ok(AnalysisAction::EditField) => {
                    self.open_header_field_prompt(dialog);
                    return;
                }
                Ok(AnalysisAction::Decoder(Setting::Cpu))
                    if let Some(name) = self.configurable(&dialog) =>
                {
                    self.open_decoder_file(name, dialog);
                    return;
                }
                Ok(AnalysisAction::Decoder(Setting::Base)) => {
                    self.open_prompt_from_analysis(PromptKind::RawBase, Some(dialog));
                    return;
                }
                Ok(command) => self.run_analysis_binding(&mut dialog, command),
                Err(reason) => {
                    if !(dialog.page == AnalysisPage::NeSelfLoader
                        || dos_overview && matches!(key.code, KeyCode::F(11 | 12)))
                    {
                        self.notice(reason);
                    }
                    false
                }
            };
            if !close {
                self.dialog = Some(Dialog::Analysis(dialog));
            } else if matches!(
                dialog.page,
                AnalysisPage::Overview | AnalysisPage::DosStubHeader
            ) && self.editor.mode() != ViewMode::Text
                && self
                    .page_image(AnalysisPage::Overview)
                    .is_some_and(|image| {
                        image.is_raw_dos_header()
                            || image.dos.is_some()
                            || image.format == BinaryFormat::Ne
                            || netware_header::is_netware(image)
                            || linear_header::is_linear(image)
                            || pe_header::is_pe(image)
                    })
            {
                // HIEW 8.63 shows a header jump's target on the first row, and
                // nothing on the last one. Entry from Code says there why it
                // opened a function descriptor.
                self.top = self.editor.cursor().get();
                self.hex_unaligned = false;
                self.show_hex_message = self.show_hex_message
                    && self
                        .editor
                        .entry_problem()
                        .is_some_and(|problem| self.message == problem);
            }
            return;
        }
        // HIEW's MZ window on a file without an executable header has only
        // its function keys and Esc (FK-19). So has the window over a
        // tolerant reading (HDR-05); its ObjTbl moves with the arrows. Pages
        // that do not draw from either reading, such as the decoder chooser,
        // keep their keys.
        // Behind a tolerant reading, the checked DOS program keeps its own
        // pages: fields, structures, symbols and the file layout.
        let program_page = self.has_program_behind()
            && dialog.page == AnalysisPage::Overview
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
            && matches!(
                key.code,
                KeyCode::Char('h' | 'H' | 'n' | 'N' | 't' | 'T' | 'g' | 'G')
            );
        // A Mach-O reading keeps S and Enter in its universal member table.
        let member_key = self
            .page_image(dialog.page)
            .is_some_and(portable_header::is_macho)
            && key.modifiers.difference(KeyModifiers::SHIFT).is_empty()
            && match dialog.page {
                AnalysisPage::Overview => matches!(key.code, KeyCode::Char('s' | 'S')),
                AnalysisPage::Slices => key.code == KeyCode::Enter,
                _ => false,
            };
        if (raw || inspected)
            && !program_page
            && !member_key
            && self
                .page_image(dialog.page)
                .is_some_and(|image| image.inspection.is_some() || image.is_raw_dos_header())
            && !(dialog.page == AnalysisPage::LoadCommands && key.code == KeyCode::Enter)
            && (dialog.page == AnalysisPage::Overview
                || !matches!(
                    key.code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::Home
                        | KeyCode::End
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                ))
        {
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        // HIEW ignores the function keys that an ELF, Mach-O or TE page
        // does not bind.
        if matches!(key.code, KeyCode::F(_))
            && dialog.page != AnalysisPage::Profiles
            && self.editor.executable().is_some_and(|image| {
                portable_header::is_elf(image)
                    || portable_header::is_macho(image)
                    || (te_header::is_te_or_object(image)
                        && matches!(
                            dialog.page,
                            AnalysisPage::Overview
                                | AnalysisPage::Fields
                                | AnalysisPage::Regions
                                | AnalysisPage::TeSectionFlags
                        ))
            })
        {
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        let page = dialog.page;
        let browse_modules = matches!(
            page,
            AnalysisPage::NeModules | AnalysisPage::LinearImports | AnalysisPage::NetwareLibraries
        ) && key.modifiers.is_empty()
            && matches!(
                key.code,
                KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Home
                    | KeyCode::End
            );
        if page == AnalysisPage::LinearImports
            && matches!(key.code, KeyCode::Char('r' | 'R'))
            && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
        {
            if dialog.rows_stale(self.page_image(dialog.page)) {
                self.notice("Structure selection is stale. Reopen the current image's records.");
            } else if let Some(record) = self.editor.executable().and_then(|image| {
                let module = image.linear_import_modules().get(dialog.selected)?;
                image.structure_ref(module.record_index)
            }) && self.analysis_dispatch(
                Command::GotoStructureRecord(record),
                "Moved to the imported module record",
            ) {
                return;
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if matches!(
            page,
            AnalysisPage::NeFlags
                | AnalysisPage::NeSelfLoader
                | AnalysisPage::LinearFlags
                | AnalysisPage::LinearImports
                | AnalysisPage::NeModules
                | AnalysisPage::DosStubHeader
                | AnalysisPage::NetwareFlags
                | AnalysisPage::NetwareLibraries
        ) && !browse_modules
        {
            if page != AnalysisPage::DosStubHeader
                && key.code == KeyCode::Enter
                && key.modifiers.is_empty()
            {
                dialog.page = AnalysisPage::Overview;
                dialog.selected = 0;
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if matches!(
            page,
            AnalysisPage::NeSegments
                | AnalysisPage::LinearObjects
                | AnalysisPage::PeDirectories
                | AnalysisPage::PeExceptions
                | AnalysisPage::PeRawImports
        ) && matches!(key.code, KeyCode::F(_))
        {
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if matches!(
            key.code,
            KeyCode::Enter
                | KeyCode::Char('a' | 'A' | 'd' | 'D' | 'i' | 'I' | 'j' | 'J' | 'r' | 'R')
        ) && dialog.rows_stale(self.page_image(dialog.page))
        {
            self.notice(STALE_IMAGE_ROWS);
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        if dialog.page.needs_symbols() {
            self.editor.refresh_symbols();
        }
        // Most terminals report Ctrl+Enter as Ctrl+J.
        if dialog.page == AnalysisPage::PeResourceStrings
            && matches!(key.code, KeyCode::Enter | KeyCode::Char('j' | 'J'))
            && key.modifiers == KeyModifiers::CONTROL
        {
            if let Some(selection) = self.structure_selection(&dialog) {
                match self.editor.find_resource_string_id(selection) {
                    Ok(()) => {
                        self.scan_position = self.editor.reference_scan_position();
                        return;
                    }
                    Err(error) => self.notice(error.to_string()),
                }
            }
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        let ne = self.editor.executable().and_then(|image| image.ne);
        if key.modifiers.intersects(
            KeyModifiers::CONTROL
                | KeyModifiers::ALT
                | KeyModifiers::SUPER
                | KeyModifiers::HYPER
                | KeyModifiers::META,
        ) || (!matches!(key.code, KeyCode::Char(_)) && !key.modifiers.is_empty())
        {
            self.notice("Modified key is unavailable in this dialog");
            self.dialog = Some(Dialog::Analysis(dialog));
            return;
        }
        let count = self.analysis_count(&dialog);
        dialog.selected = dialog.selected.min(count.saturating_sub(1));
        let previous = (dialog.page, dialog.selected);
        let mut close = false;
        let dos = self.editor.executable().and_then(|image| image.dos);
        match key.code {
            code if (dialog.page.is_symbols() || dialog.page == AnalysisPage::PeRawImports)
                && dialog.scroll.step(code, &mut dialog.selected, count) => {}
            KeyCode::Up => dialog.selected = dialog.selected.saturating_sub(1),
            KeyCode::Down => {
                dialog.selected = dialog
                    .selected
                    .saturating_add(1)
                    .min(count.saturating_sub(1))
            }
            KeyCode::PageUp => dialog.selected = dialog.selected.saturating_sub(12),
            KeyCode::PageDown => {
                dialog.selected = dialog
                    .selected
                    .saturating_add(12)
                    .min(count.saturating_sub(1))
            }
            KeyCode::Home => dialog.selected = 0,
            KeyCode::End => dialog.selected = count.saturating_sub(1),
            KeyCode::Left if dialog.page.is_structures() => {
                dialog.detail_scroll = dialog.detail_scroll.saturating_sub(48);
            }
            KeyCode::Right if dialog.page.is_structures() => {
                let length = self
                    .editor
                    .executable()
                    .and_then(|image| dialog.structure_rows_from(image, dialog.selected).next())
                    .map_or(0, |(_, record)| {
                        escaped_text(&record.detail).chars().count()
                    });
                dialog.detail_scroll = dialog
                    .detail_scroll
                    .saturating_add(48)
                    .min(length.saturating_sub(1));
            }
            KeyCode::Char(number @ '0'..='9')
                if dialog.page == AnalysisPage::Profiles
                    && usize::from(number as u8 - b'0') < self.decode_profiles().len() =>
            {
                dialog.selected = (number as u8 - b'0') as usize;
            }
            KeyCode::Char('c' | 'C') if dialog.page == AnalysisPage::Profiles => {
                if let Some(name) = self.configurable(&dialog) {
                    self.open_decoder_file(name, dialog);
                    return;
                }
                self.change_decoder_setting(&dialog, Setting::Cpu);
            }
            KeyCode::Char('a' | 'A') if dialog.page == AnalysisPage::Profiles => {
                self.change_decoder_setting(&dialog, Setting::ArmRevision);
            }
            KeyCode::Char('l' | 'L') if dialog.page == AnalysisPage::Profiles => {
                self.analysis_dispatch(
                    Command::SetEndian(Some(Endian::Little)),
                    "Explicit little-endian decoding",
                );
            }
            KeyCode::Char('b' | 'B') if dialog.page == AnalysisPage::Profiles => {
                self.analysis_dispatch(
                    Command::SetEndian(Some(Endian::Big)),
                    "Big-endian selected; unsupported decoding remains explicit",
                );
            }
            KeyCode::Char('e' | 'E') if dialog.page == AnalysisPage::Profiles => {
                self.analysis_dispatch(
                    Command::SetEndian(None),
                    "Byte order follows the parsed image or raw default",
                );
            }
            KeyCode::Char('r' | 'R') if dialog.page == AnalysisPage::Profiles => {
                self.change_decoder_setting(&dialog, Setting::Raw);
            }
            KeyCode::Char('v' | 'V') if dialog.page == AnalysisPage::Profiles => {
                self.open_prompt_from_analysis(PromptKind::RawBase, Some(dialog));
                return;
            }
            KeyCode::Char('h' | 'H')
                if (dos.is_some()
                    || ne.is_some()
                    || is_pe
                    || is_linear
                    || self
                        .editor
                        .executable()
                        .is_some_and(|image| image.netware.is_some()))
                    && dialog.page != AnalysisPage::Profiles =>
            {
                dialog.show_page(AnalysisPage::Fields, self.editor.executable());
            }
            KeyCode::F(8) if dialog.page != AnalysisPage::Profiles => {
                dialog.show_page(AnalysisPage::Overview, self.editor.executable());
            }
            KeyCode::F(5) if dialog.page != AnalysisPage::Profiles => {
                close = self.goto_executable_entry();
            }
            KeyCode::F(6) if dialog.page != AnalysisPage::Profiles => {
                if ne.is_some() {
                    dialog.show_page(AnalysisPage::Structures, self.editor.executable());
                } else {
                    self.show_prepared_analysis_page(&mut dialog, AnalysisPage::Regions);
                }
            }
            KeyCode::F(4) if dialog.page != AnalysisPage::Profiles => {
                dialog.show_page(AnalysisPage::Fields, self.editor.executable());
            }
            KeyCode::Char('s' | 'S') if dialog.page != AnalysisPage::Profiles => {
                match self.page_image(AnalysisPage::Slices) {
                    // Only a universal Mach-O has members to choose.
                    Some(image)
                        if portable_header::member_count(image) == 0
                            && !portable_header::is_universal_directory(image) =>
                    {
                        self.notice("This file is not a universal Mach-O");
                    }
                    image => {
                        let current = image.and_then(|image| image.selected_slice);
                        dialog.show_page(AnalysisPage::Slices, image);
                        // The table opens on the member in view.
                        dialog.selected = current.unwrap_or(0);
                    }
                }
            }
            KeyCode::F(7) if dialog.page != AnalysisPage::Profiles => {
                self.run_analysis_binding(&mut dialog, AnalysisAction::Page(AnalysisPage::Imports));
            }
            KeyCode::F(9) if dialog.page != AnalysisPage::Profiles => {
                self.run_analysis_binding(&mut dialog, AnalysisAction::Page(AnalysisPage::Exports));
            }
            KeyCode::Char('n' | 'N') if dialog.page != AnalysisPage::Profiles => {
                self.run_analysis_binding(&mut dialog, AnalysisAction::Page(AnalysisPage::Symbols));
            }
            KeyCode::Char('t' | 'T') if dialog.page != AnalysisPage::Profiles => {
                dialog.show_page(AnalysisPage::Structures, self.editor.executable());
            }
            KeyCode::Char('g' | 'G') if dialog.page != AnalysisPage::Profiles => {
                match self.editor.file_layout_snapshot() {
                    Ok(snapshot) => {
                        dialog.layout = Some(snapshot);
                        dialog.page = AnalysisPage::FileLayout;
                        dialog.selected = 0;
                    }
                    Err(error) => self.notice(error.to_string()),
                }
            }
            KeyCode::Char('b' | 'B') if dialog.page == AnalysisPage::FileLayout && count > 0 => {
                close = self.follow_file_layout_range(&dialog, true);
            }
            KeyCode::Char('d' | 'D') if dialog.page.is_structures() || dialog.page.is_symbols() => {
                let source =
                    key.code == KeyCode::Char('D') || key.modifiers.contains(KeyModifiers::SHIFT);
                self.open_logical_section(dialog, source);
                return;
            }
            KeyCode::Char('j' | 'J') if dialog.pe_imports.is_some() => {
                if let Some(index) = self.symbol_index(&dialog) {
                    close = self.analysis_dispatch(
                        Command::GotoSymbol(index),
                        "Moved to the checked import pointer slot",
                    );
                }
            }
            KeyCode::Tab if dialog.page == AnalysisPage::PeResources => {
                dialog.pe_resource_addresses = !dialog.pe_resource_addresses;
            }
            KeyCode::Char('*') if dialog.page == AnalysisPage::PeResources => {
                self.mark_pe_resource(&dialog);
            }
            KeyCode::Char('j' | 'J') if dialog.page == AnalysisPage::PeResourceStrings => {
                if let Some(selection) = self.structure_selection(&dialog) {
                    close = self.analysis_dispatch(
                        Command::GotoStructure(selection),
                        "Moved to the selected UTF-16 resource value",
                    );
                }
            }
            KeyCode::Char('r' | 'R') if dialog.page.is_structures() => {
                if let Some(selection) = self.structure_selection(&dialog) {
                    close = self.analysis_dispatch(
                        Command::GotoStructureRecord(selection),
                        "Moved to exact structure record bytes; no repair is performed",
                    );
                }
            }
            KeyCode::Char('i' | 'I') if dialog.page.is_symbols() => {
                self.run_analysis_binding(&mut dialog, AnalysisAction::SymbolInfo);
            }
            KeyCode::Char('a' | 'A') if dialog.page.is_symbols() => {
                if self.symbol_index(&dialog).is_some_and(|index| {
                    self.editor
                        .symbols()
                        .is_some_and(|table| !table.coff_auxiliaries(index).is_empty())
                }) {
                    dialog.nested_scroll = ListScroll::default();
                    dialog.coff_auxiliary = Some(0);
                } else {
                    self.notice("This symbol has no COFF auxiliary records");
                }
            }
            KeyCode::Char('r' | 'R') if dialog.page == AnalysisPage::PeRawImports => {
                close = self.follow_raw_import(
                    &dialog,
                    pe_raw_imports::RawImports::record,
                    "Moved to the stored import entry",
                );
            }
            KeyCode::Char('r' | 'R') if dialog.page.is_symbols() => {
                if let Some(index) = self.symbol_index(&dialog) {
                    close = self.analysis_dispatch(
                        Command::GotoSymbolRecord(index),
                        "Moved to symbol metadata bytes; no structural repair is performed",
                    );
                }
            }
            KeyCode::Enter => match dialog.page {
                AnalysisPage::Imports if dialog.pe_imports.is_some() => {
                    close = self.run_analysis_binding(&mut dialog, AnalysisAction::ReferPeImport);
                }
                page if page.is_symbols() => {
                    if let Some(index) = self.symbol_index(&dialog) {
                        close = self
                            .analysis_dispatch(Command::GotoSymbol(index), "Moved to symbol bytes");
                    }
                }
                AnalysisPage::SymbolTable => {
                    let symbol = self.editor.symbols().and_then(|table| {
                        let row = *dialog.symbol_table.as_ref()?.rows().get(dialog.selected)?;
                        match table.elf_rows().get(row) {
                            Some(row) => row.symbol,
                            None => table.macho_rows().get(row).and_then(|row| row.symbol),
                        }
                    });
                    match symbol {
                        Some(index) => {
                            close = self.analysis_dispatch(
                                Command::GotoSymbol(index),
                                "Moved to symbol bytes",
                            );
                        }
                        None if count > 0 => {
                            self.notice("This entry is not in the symbol view; N lists those");
                        }
                        None => {}
                    }
                }
                AnalysisPage::Profiles => {
                    let mode = self
                        .decode_profiles()
                        .get(dialog.selected)
                        .copied()
                        .flatten();
                    // A decoder that needs a file asks for it once.
                    if let Some(name) = self.unconfigured(mode) {
                        self.open_decoder_file(name, dialog);
                        return;
                    }
                    if self.analysis_dispatch(
                        Command::SetDecodeMode(mode),
                        "Decoder selection applied",
                    ) {
                        close = self.analysis_dispatch(Command::SetMode(ViewMode::Code), "Code view; '/' resyncs, displayed labels follow destinations, Backspace returns");
                    }
                }
                AnalysisPage::Regions if count > 0 && is_pe => {
                    if let Some(image) = self.editor.executable() {
                        if let Some(region) = image.pe_section_region_index(dialog.selected) {
                            close = self.analysis_dispatch(
                                Command::GotoRegion(region),
                                "Moved to the selected section's file bytes",
                            );
                            if close && self.editor.mode() != ViewMode::Text {
                                self.top = self.editor.cursor().get();
                                self.hex_unaligned = false;
                                self.show_hex_message = false;
                            }
                        } else if let Some(reason) = image
                            .pe_sections()
                            .get(dialog.selected)
                            .and_then(|section| section.unavailable)
                        {
                            self.notice(reason);
                        }
                    }
                }
                AnalysisPage::Regions if count > 0 && is_te => {
                    let selected = dialog.selected;
                    let target = self.editor.executable().and_then(|image| {
                        if image.coff_object().is_some() {
                            let bytes = image.coff_section_bytes(selected)?;
                            return Some(Command::GotoFileTarget(bytes.offset));
                        }
                        let sections = te_header::sections(image);
                        Some(Command::GotoRegion(sections.get(selected)?.region?))
                    });
                    if let Some(target) = target {
                        close = self.analysis_dispatch(
                            target,
                            "Moved to the selected section's file bytes",
                        );
                    }
                }
                AnalysisPage::Regions if count > 0 => {
                    close = self.analysis_dispatch(
                        Command::GotoRegion(dialog.selected),
                        "Moved to the selected region's file bytes",
                    );
                }
                AnalysisPage::ElfLibraries => {
                    dialog.show_page(AnalysisPage::Overview, self.editor.executable());
                }
                page @ (AnalysisPage::ElfPrograms
                | AnalysisPage::ElfSections
                | AnalysisPage::MachOSections
                | AnalysisPage::MachOSegments)
                    if count > 0 =>
                {
                    close = self.follow_portable_row(page, dialog.selected);
                }
                AnalysisPage::FileLayout if count > 0 => {
                    close = self.follow_file_layout_range(&dialog, false);
                }
                AnalysisPage::PeResourceStrings => {}
                AnalysisPage::PeRawImports => {
                    close = self.follow_raw_import(
                        &dialog,
                        pe_raw_imports::RawImports::address,
                        "Moved to the import address table",
                    );
                }
                // HIEW 8.63 follows a load command to its own bytes.
                AnalysisPage::LoadCommands => {
                    if let Some(selection) = self.structure_selection(&dialog) {
                        close = self.analysis_dispatch(
                            Command::GotoStructureRecord(selection),
                            "Moved to the load command",
                        );
                    } else if let Some(offset) = self.page_image(dialog.page).and_then(|image| {
                        portable_header::inspected_command(image, dialog.selected)
                    }) {
                        // A tolerant reading (HDR-05) knows where each
                        // stored command starts.
                        close = self.analysis_dispatch(
                            Command::GotoFileTarget(offset),
                            "Moved to the load command",
                        );
                    }
                }
                AnalysisPage::PeDirectories => {
                    close =
                        self.run_analysis_binding(&mut dialog, AnalysisAction::PeDirectoryTarget);
                }
                page if page.is_structures() => {
                    if let Some(selection) = self.structure_selection(&dialog) {
                        close = self.analysis_dispatch(
                            Command::GotoStructure(selection),
                            "Moved to the structure's checked target bytes",
                        );
                        if close {
                            match (dialog.page, self.editor.mode()) {
                                (
                                    AnalysisPage::NeSegments | AnalysisPage::LinearObjects,
                                    ViewMode::Hex,
                                ) => {
                                    self.top = self.editor.cursor().get();
                                    self.hex_unaligned = false;
                                    self.show_hex_message = false;
                                }
                                (AnalysisPage::LinearObjects, ViewMode::Code) => {
                                    self.top = self.editor.cursor().get();
                                }
                                _ => {}
                            }
                        }
                    }
                }
                AnalysisPage::Fields if count > 0 => {
                    if dialog.field_edit {
                        self.open_header_field_prompt(dialog);
                        return;
                    }
                    if let Some(offset) = self
                        .editor
                        .executable()
                        .and_then(|image| image.header_field(dialog.field_index(dialog.selected)?))
                        .map(|field| field.range.offset)
                    {
                        close = self.analysis_dispatch(
                            Command::GotoFileTarget(offset),
                            "Moved to the header field's exact backing bytes",
                        );
                    }
                }
                // HIEW's alert shows first, over the table (MACHO-04).
                AnalysisPage::Slices
                    if count > 0
                        && dialog.member_alert.take().is_none()
                        && let Some(message) =
                            self.editor.universal_member_alert(dialog.selected) =>
                {
                    dialog.member_alert = Some(MemberAlert::Showing(message));
                }
                // A tolerant reading (HDR-05) reads the chosen member's
                // stored header; the parser's message stays on the status
                // row.
                AnalysisPage::Slices if count > 0 && self.editor.executable().is_none() => {
                    match self.editor.select_inspected_member(dialog.selected) {
                        Ok(()) => {
                            dialog.page = AnalysisPage::Overview;
                            dialog.selected = 0;
                        }
                        Err(error) => self.notice(error.to_string()),
                    }
                }
                AnalysisPage::Slices if count > 0 => {
                    match self.dispatch_checked(Command::SelectSlice(dialog.selected)) {
                        Ok(_) => {
                            self.notice(
                                "Container slice selected; mapping and decoder metadata refreshed",
                            );
                            dialog.page = AnalysisPage::Overview;
                            dialog.selected = 0;
                        }
                        Err(error) => self.notice(error.to_string()),
                    }
                }
                _ => {}
            },
            _ => {}
        }
        if !close {
            if previous != (dialog.page, dialog.selected) {
                dialog.detail_scroll = 0;
            }
            if dialog.page.is_symbols() {
                self.editor.refresh_symbols();
            }
            self.dialog = Some(Dialog::Analysis(dialog));
        }
    }

    /// Mark exactly the payload of the selected resource. The list stays open, as in HIEW.
    fn mark_pe_resource(&mut self, dialog: &AnalysisDialog) {
        if dialog.rows_stale(self.page_image(dialog.page)) {
            self.notice(STALE_IMAGE_ROWS);
            return;
        }
        let range = self.editor.executable().and_then(|image| {
            let resource = dialog.selected_pe_resource(image)?;
            image.records.get(resource.record_index)?.target
        });
        let Some(range) = range else {
            self.notice("No checked resource payload is available");
            return;
        };
        match self.editor.dispatch(Command::SelectFileBlock(range)) {
            Ok(_) => self.hint(format!(
                "Marked {} bytes at {:X}",
                range.len,
                range.offset.get()
            )),
            Err(error) => self.notice(error.to_string()),
        }
    }

    fn open_pe_resource_store(&mut self, dialog: AnalysisDialog) {
        let selected = self.editor.executable().and_then(|image| {
            let resource = dialog.selected_pe_resource(image)?;
            let target = image.records.get(resource.record_index)?.target?;
            Some((target, pe_resources::filename(resource)))
        });
        if let Some((range, filename)) = selected {
            self.dialog = Some(Dialog::BlockWrite(super::BlockWrite::for_resource(
                range, &filename, dialog,
            )));
        } else {
            self.dialog = Some(Dialog::Analysis(dialog));
        }
    }

    fn pe_import_picker_key(
        &mut self,
        mut dialog: AnalysisDialog,
        key: KeyEvent,
        mut picker: PeImportPicker,
    ) {
        if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
            dialog.help = Some(nested_list_help(HelpTopic::PeImportPicker));
        } else if is_info_key(key) {
            self.run_analysis_binding(&mut dialog, AnalysisAction::SymbolInfo);
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            dialog.pe_import_picker = None;
        } else if dialog.rows_stale(self.page_image(dialog.page)) {
            self.notice(STALE_IMAGE_ROWS);
        } else if let Some(table) = self.editor.symbols() {
            let entries = picker.entries(table);
            let selection = entries
                .get(picker.selected)
                .map(|(index, descriptor)| (*index, descriptor.record.offset));
            match (key.code, key.modifiers) {
                (code, KeyModifiers::NONE)
                    if dialog
                        .nested_scroll
                        .step(code, &mut picker.selected, entries.len()) => {}
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    if let Some((index, _)) = selection
                        && let Some(list) = &mut dialog.pe_imports
                    {
                        list.select_library(table, Some(index));
                        dialog.pe_import_picker = None;
                        dialog.selected = 0;
                        dialog.detail_scroll = 0;
                    }
                }
                (KeyCode::Char('r' | 'R'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                    if let Some((_, offset)) = selection
                        && self.analysis_dispatch(
                            Command::GotoFileTarget(offset),
                            "Moved to the checked DLL descriptor",
                        )
                    {
                        return;
                    }
                }
                _ => {}
            }
            if dialog.pe_import_picker.is_some() {
                dialog.pe_import_picker = Some(picker);
            }
        }
        self.dialog = Some(Dialog::Analysis(dialog));
    }

    fn coff_auxiliary_key(&mut self, mut dialog: AnalysisDialog, key: KeyEvent, selected: usize) {
        if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
            dialog.help = Some(nested_list_help(HelpTopic::CoffAuxiliaries));
        } else if is_info_key(key) {
            self.run_analysis_binding(&mut dialog, AnalysisAction::SymbolInfo);
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            dialog.coff_auxiliary = None;
        } else if dialog.rows_stale(self.page_image(dialog.page)) {
            self.notice(STALE_IMAGE_ROWS);
        } else if key.modifiers.is_empty()
            && let Some(index) = self.symbol_index(&dialog)
            && let Some(table) = self.editor.symbols()
            && let Some(offset) = table
                .coff_auxiliaries(index)
                .get(selected)
                .map(|row| row.record.offset)
        {
            let count = table.coff_auxiliaries(index).len();
            let mut next = selected;
            let next = match key.code {
                code if dialog.nested_scroll.step(code, &mut next, count) => next,
                KeyCode::Enter => {
                    if self.analysis_dispatch(
                        Command::GotoFileTarget(offset),
                        "Moved to COFF auxiliary record bytes",
                    ) {
                        return;
                    }
                    selected
                }
                _ => selected,
            };
            dialog.coff_auxiliary = Some(next);
        }
        self.dialog = Some(Dialog::Analysis(dialog));
    }

    fn legacy_export_key(&mut self, mut dialog: AnalysisDialog, key: KeyEvent) {
        let Some(list) = &mut dialog.legacy_exports else {
            return;
        };
        let image = self.editor.executable();
        let current = image.filter(|image| list.is_current(image));
        if list.filter().is_some()
            && let Some(image) = current
        {
            list.filter_key(image, key);
        } else if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            dialog.page = AnalysisPage::Overview;
            dialog.legacy_exports = None;
        } else if let Some(image) = current {
            let linear = dialog.page == AnalysisPage::LinearExports;
            let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
            let raw = linear
                && matches!(key.code, KeyCode::Char('r' | 'R'))
                && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
            let logical = linear
                && matches!(key.code, KeyCode::Char('d' | 'D'))
                && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT);
            if enter || raw || logical {
                if let Some(selection) = list.selection(image) {
                    if logical
                        || (linear
                            && enter
                            && image.logical_target(selection.index).is_some()
                            && image.records[selection.index].target.is_none())
                    {
                        let source = logical
                            && (key.code == KeyCode::Char('D')
                                || key.modifiers.contains(KeyModifiers::SHIFT));
                        self.open_logical_section(dialog, source);
                        return;
                    }
                    let action = if raw {
                        Command::GotoStructureRecord(selection)
                    } else {
                        Command::GotoStructureInCode(selection)
                    };
                    match self.dispatch_checked(action) {
                        Ok(_) => return,
                        Err(error) => self.notice(error.to_string()),
                    }
                }
            } else if let Some(action) = modal_keys::action(LEGACY_EXPORT_BINDINGS, key) {
                if let Ok(action) = action {
                    self.run_analysis_binding(&mut dialog, action);
                }
            } else {
                list.move_key(
                    key,
                    usize::from(self.viewport_area.height.saturating_sub(6)),
                );
            }
        } else {
            self.notice("Export selection is stale. Reopen the current image's exports.");
        }
        self.dialog = Some(Dialog::Analysis(dialog));
    }

    pub(super) fn render_cut_section_name(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) {
        // A message of a key and the problem of a damaged file are more urgent.
        if dialog.help.is_some() || (self.show_hex_message && !self.message.is_empty()) {
            return;
        }
        let edit = dialog.pe_edit.as_ref().and_then(pe_edit::PeEdit::sections);
        if let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| image.inspection.is_none())
            && let Some(name) = cut_section_name(image, dialog.page, dialog.selected, edit)
        {
            render_header_message(frame, area, &name);
        }
    }

    pub(super) fn render_analysis_dialog(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) -> super::mouse::ListFrame {
        self.render_image_dialog(frame, area, dialog);
        // F3 header lists and the PE editors draw over their window, which
        // may read a rejected PE header behind a DOS program (HDR-05).
        if dialog.pe_edit.is_some()
            && let Some(image) = self
                .page_image(dialog.page)
                .or_else(|| self.editor.executable())
                .or_else(|| self.editor.raw_dos_header())
                .or_else(|| self.editor.header_inspection())
        {
            pe_edit::render_overlay(frame, area, image, dialog);
        }
        super::mouse::ListFrame::default()
    }

    fn render_image_dialog(&self, frame: &mut Frame<'_>, area: Rect, dialog: &AnalysisDialog) {
        if dialog.page == AnalysisPage::Profiles {
            self.render_decoder_chooser(frame, area, dialog);
            return;
        }
        if dialog.page == AnalysisPage::FileLayout {
            self.render_file_layout(frame, area, dialog);
            return;
        }
        if dialog.rows_stale(self.page_image(dialog.page)) {
            let content = dialog_surface(frame, area, 72, 7, " Executable metadata ", PANEL);
            frame.render_widget(Paragraph::new(STALE_IMAGE_ROWS).style(PANEL), content);
            return;
        }
        if dialog.page == AnalysisPage::Fields
            && !dialog.field_edit
            && let Some(image) = self
                .page_image(dialog.page)
                .filter(|image| uses_field_list(image))
        {
            let row = |row| {
                let field = image.header_field(dialog.field_index(row)?)?;
                Some(pe_edit::field_row(&field))
            };
            pe_edit::render_field_list(
                frame,
                area,
                dialog.field_count(image),
                dialog.selected,
                row,
            );
            return;
        }
        let decoder = &self.header_decoder();
        // The Mach-O lists and tables open over the header, as in HIEW 8.63.
        if matches!(
            dialog.page,
            AnalysisPage::Overview
                | AnalysisPage::Regions
                | AnalysisPage::MachOFlags
                | AnalysisPage::LoadCommands
                | AnalysisPage::MachOSections
                | AnalysisPage::MachOSegments
                | AnalysisPage::MachOSectionFlags
                | AnalysisPage::MachOSegmentFlags
                | AnalysisPage::Slices
        ) && let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| portable_header::is_macho(image))
        {
            let (cursor, selected) = (self.editor.cursor(), dialog.selected);
            // A universal file with no member to read shows its table alone.
            if !portable_header::is_universal_directory(image) {
                portable_header::render_macho_header(frame, area, image, decoder);
            }
            match dialog.page {
                AnalysisPage::MachOFlags => portable_header::render_macho_flags(frame, area, image),
                AnalysisPage::LoadCommands => {
                    portable_header::render_macho_load_commands(frame, area, image, selected)
                }
                AnalysisPage::MachOSections => {
                    portable_header::render_macho_sections(frame, area, image, selected, cursor);
                }
                AnalysisPage::MachOSegments => {
                    portable_header::render_macho_segments(frame, area, image, selected, cursor);
                }
                AnalysisPage::MachOSectionFlags => {
                    portable_header::render_macho_sections(frame, area, image, selected, cursor);
                    portable_header::render_section_flags(frame, area, image, selected);
                }
                AnalysisPage::MachOSegmentFlags => {
                    portable_header::render_macho_segments(frame, area, image, selected, cursor);
                    portable_header::render_segment_flags(frame, area, image, selected);
                }
                AnalysisPage::Regions => {
                    portable_header::render_regions(frame, area, image, selected, cursor);
                }
                AnalysisPage::Slices => {
                    portable_header::render_universal_members(frame, area, image, selected);
                }
                _ => {}
            }
            // A tolerant reading (HDR-05) keeps the parser's message on the
            // status row unless a key's own message takes it.
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        // HIEW 8.63's TE window, and ObjTbl with its flags over it.
        if matches!(
            dialog.page,
            AnalysisPage::Overview | AnalysisPage::Regions | AnalysisPage::TeSectionFlags
        ) && let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| te_header::is_te_or_object(image))
        {
            let (cursor, selected) = (self.editor.cursor(), dialog.selected);
            let table = dialog.page != AnalysisPage::Overview;
            if image.coff_object().is_some() {
                pe_header::render_summary(frame, area, image, dialog.timestamp_utc, decoder);
                if table {
                    let outside = te_header::current_section(image, cursor).is_none();
                    pe_header::render_sections(frame, area, image, selected, outside, None);
                }
            } else {
                te_header::render_header(frame, area, image, decoder);
                if table {
                    te_header::render_sections(frame, area, image, selected, cursor);
                }
            }
            if dialog.page == AnalysisPage::TeSectionFlags
                && let Some(flags) = te_header::sections(image)
                    .get(dialog.selected)
                    .and_then(|section| section.flags.value())
            {
                pe_edit::render_section_flags(frame, area, flags as u32);
            }
            // A key's own message, such as why it is gray, takes the row.
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        // A tolerant ELF reading (HDR-05) opens the header and its two
        // tables, with the parser's message on the status row.
        if matches!(
            dialog.page,
            AnalysisPage::Overview | AnalysisPage::ElfPrograms | AnalysisPage::ElfSections
        ) && self.editor.executable().is_none()
            && let Some(image) = self
                .page_image(dialog.page)
                .filter(|image| portable_header::is_elf(image))
            && let Some(inspection) = &image.inspection
        {
            let cursor = self.editor.cursor();
            portable_header::render_elf_header(frame, area, image, decoder);
            match dialog.page {
                AnalysisPage::ElfPrograms => portable_header::render_elf_programs(
                    frame,
                    area,
                    image,
                    dialog.selected,
                    cursor,
                ),
                AnalysisPage::ElfSections => portable_header::render_elf_sections(
                    frame,
                    area,
                    image,
                    dialog.selected,
                    cursor,
                ),
                _ => {}
            }
            if !(self.show_hex_message && !self.message.is_empty()) {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        let elf = self
            .editor
            .executable()
            .is_some_and(portable_header::is_elf);
        if ((elf && matches!(dialog.page, AnalysisPage::Overview | AnalysisPage::Regions))
            || dialog.page.is_portable_table())
            && dialog.page != AnalysisPage::LoadCommands
            && let Some(image) = self.editor.executable()
        {
            let cursor = self.editor.cursor();
            let selected = dialog.selected;
            // The ELF tables and lists open over the header, as in HIEW 8.63.
            if elf {
                portable_header::render_elf_header(frame, area, image, decoder);
                if dialog.page == AnalysisPage::Overview
                    && (!self.show_hex_message || self.message.is_empty())
                    && let Some(note) = image.elf_header_notes().next()
                {
                    render_header_message(frame, area, &note);
                }
            }
            match dialog.page {
                AnalysisPage::ElfPrograms => {
                    portable_header::render_elf_programs(frame, area, image, selected, cursor);
                }
                AnalysisPage::ElfSections => {
                    portable_header::render_elf_sections(frame, area, image, selected, cursor);
                }
                AnalysisPage::Regions => {
                    portable_header::render_regions(frame, area, image, selected, cursor);
                }
                AnalysisPage::SymbolTable => {
                    let list = dialog.symbol_table.as_deref();
                    portable_header::render_symbol_table(
                        frame,
                        area,
                        image,
                        self.editor.symbols(),
                        list,
                        selected,
                    );
                    if let Some(list) = list {
                        list.render_filter(frame, area, dialog.help.is_none());
                    }
                }
                AnalysisPage::ElfLibraries => portable_header::render_elf_libraries(
                    frame,
                    area,
                    self.editor.symbols(),
                    selected,
                ),
                _ => {}
            }
            // Without readable symbols SymTbl and Librar have no rows. The
            // status row says why, as in the N list.
            if dialog.page.needs_symbols()
                && self.editor.symbols().is_none()
                && (!self.show_hex_message || self.message.is_empty())
            {
                render_header_message(frame, area, self.symbol_load_problem());
            }
            return;
        }
        // OldHdr replaces the PE summary with the DOS stub panel, as in HIEW 8.63.
        if !matches!(
            dialog.page,
            AnalysisPage::Profiles | AnalysisPage::DosStubHeader
        ) && let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| pe_header::is_pe(image))
        {
            let utc = dialog.timestamp_utc;
            pe_header::render_summary(frame, area, image, utc, decoder);
            // A tolerant reading (HDR-05): ObjTbl lists the stored headers,
            // F2 shows the selected section's valid flags, and the status
            // row gives the parser's message unless a key's own takes it.
            if let Some(inspection) = &image.inspection {
                if dialog.page != AnalysisPage::Overview {
                    pe_header::render_sections(frame, area, image, dialog.selected, true, None);
                }
                if dialog.page == AnalysisPage::TeSectionFlags
                    && let Some(flags) = te_header::sections(image)
                        .get(dialog.selected)
                        .and_then(|section| section.flags.value())
                {
                    pe_edit::render_section_flags(frame, area, flags as u32);
                }
                if !(self.show_hex_message && !self.message.is_empty()) {
                    render_inspection_problem(frame, area, inspection);
                }
                return;
            }
            match dialog.page {
                AnalysisPage::Overview => return,
                AnalysisPage::PeResourceStrings => {
                    pe_header::render_resource_strings(frame, area, image, dialog);
                    return;
                }
                AnalysisPage::PeRawImports => {
                    if let Some(raw) = &dialog.pe_raw_imports {
                        raw.render(frame, area, image, dialog.selected, &dialog.scroll);
                        if (!self.show_hex_message || self.message.is_empty())
                            && let Some(text) = raw.description(dialog.selected)
                        {
                            render_header_message(frame, area, &text);
                        }
                    }
                    return;
                }
                AnalysisPage::PeDirectories => {
                    pe_directories::render(frame, area, image, dialog.selected);
                    if let Some(info) = &dialog.symbol_info {
                        info.render(frame, area);
                    }
                    return;
                }
                AnalysisPage::PeExceptions => {
                    pe_exceptions::render(frame, area, image, dialog.selected);
                    if (!self.show_hex_message || self.message.is_empty())
                        && let Some(text) = pe_exceptions::description(image, dialog.selected)
                    {
                        render_header_message(frame, area, &text);
                    }
                    return;
                }
                AnalysisPage::Regions => {
                    let sections = dialog.pe_edit.as_ref().and_then(pe_edit::PeEdit::sections);
                    // HIEW 8.63 drops the label once F8 deletes a row, until ObjTbl closes.
                    let offset_out = pe_header::current_section(image, self.editor.cursor())
                        .is_none()
                        && !sections.is_some_and(pe_edit::SectionEdit::deleted);
                    let edit = sections.filter(|edit| edit.table.is_changed());
                    let text = |index| edit.and_then(|edit| edit.row_text(index));
                    pe_header::render_sections(
                        frame,
                        area,
                        image,
                        dialog.selected,
                        offset_out,
                        edit.map(|edit| {
                            (edit.table.len(), &text as &dyn Fn(usize) -> Option<String>)
                        }),
                    );
                    return;
                }
                _ => {}
            }
        }
        if matches!(
            dialog.page,
            AnalysisPage::Overview
                | AnalysisPage::LinearFlags
                | AnalysisPage::LinearObjects
                | AnalysisPage::LinearImports
                | AnalysisPage::LinearExports
        ) && let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| linear_header::is_linear(image))
        {
            let selected = (dialog.page == AnalysisPage::LinearObjects).then_some(dialog.selected);
            linear_header::render(frame, area, image, selected, self.editor.cursor(), decoder);
            match dialog.page {
                AnalysisPage::LinearFlags => linear_header::render_flags(frame, area, image),
                AnalysisPage::LinearExports => {
                    if let Some(list) = &dialog.legacy_exports
                        && list.is_current(image)
                    {
                        list.render(frame, area, image, false, dialog.help.is_none());
                    }
                }
                AnalysisPage::LinearImports => render_legacy_name_list(
                    frame,
                    area,
                    "═ Import module ",
                    image
                        .linear_import_modules()
                        .iter()
                        .map(|module| module.name.as_str()),
                    dialog.selected,
                ),
                _ => {}
            }
            // A tolerant reading (HDR-05) gives the parser's message on the
            // status row unless a key's own message takes it.
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        if dialog.page == AnalysisPage::NeExports {
            if let Some(image) = self.editor.executable()
                && image.ne.is_some()
                && let Some(list) = &dialog.legacy_exports
                && list.is_current(image)
            {
                ne_header::render(frame, area, image, None, self.editor.cursor(), decoder);
                list.render(
                    frame,
                    area,
                    image,
                    self.editor.mode() == ViewMode::Code,
                    dialog.help.is_none(),
                );
            }
            return;
        }
        if matches!(
            dialog.page,
            AnalysisPage::Overview
                | AnalysisPage::NeSegments
                | AnalysisPage::NeFlags
                | AnalysisPage::NeSelfLoader
                | AnalysisPage::NeModules
        ) && let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| image.format == BinaryFormat::Ne)
        {
            let selected = (dialog.page == AnalysisPage::NeSegments).then_some(dialog.selected);
            ne_header::render(frame, area, image, selected, self.editor.cursor(), decoder);
            match dialog.page {
                AnalysisPage::NeFlags => ne_header::render_flags(frame, area, image),
                AnalysisPage::NeSelfLoader => {
                    if let Some(loader) = image.ne.and_then(|ne| ne.self_loader) {
                        ne_header::render_self_loader(frame, area, image, loader);
                    }
                }
                AnalysisPage::NeModules => {
                    ne_header::render_modules(frame, area, image, dialog.selected)
                }
                _ => {}
            }
            // A tolerant reading (HDR-05) gives the parser's message on the
            // status row unless a key's own message takes it.
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        if dialog.page.is_symbols() {
            let status = self.render_symbol_dialog(frame, area, dialog);
            if (!self.show_hex_message || self.message.is_empty())
                && let Some(status) = status
            {
                render_header_message(frame, area, &status);
            }
            return;
        }
        if dialog.page.is_structures() {
            self.render_structure_dialog(frame, area, dialog);
            return;
        }
        if dialog.page == AnalysisPage::Overview
            && let Some(image) = self
                .page_image(dialog.page)
                .filter(|image| image.is_raw_dos_header())
            && let Some(stub) = image.dos_stub
        {
            super::dos_header::render_raw(frame, area, image, stub, decoder);
            // An MZ header that fails its checks (HDR-05).
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        if dialog.page == AnalysisPage::DosStubHeader
            && let Some(image) = self.page_image(dialog.page)
            && let Some(stub) = image.dos_stub
        {
            super::dos_header::render_stub(frame, area, image, stub);
            // OldHdr over a tolerant reading keeps the parser's message
            // (HDR-06).
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        if let Some(image) = self.editor.executable() {
            let dos = (dialog.page == AnalysisPage::Overview)
                .then_some(image.dos)
                .flatten();
            if let Some(dos) = dos {
                let overlay = (dialog.page == AnalysisPage::Overview)
                    .then(|| dialog.selected.checked_sub(1))
                    .flatten();
                let hidden =
                    super::dos_header::render_summary(frame, area, image, dos, overlay, decoder);
                if let Some(note) = image.notes.first().filter(|_| hidden)
                    && !(self.show_hex_message && !self.message.is_empty())
                {
                    render_header_message(frame, area, note);
                }
                return;
            }
        }
        if dialog.page == AnalysisPage::Overview
            && let Some(image) = self.editor.executable()
            && image.format == BinaryFormat::Com
        {
            super::dos_header::render_com(frame, area, image, decoder);
            return;
        }
        if matches!(
            dialog.page,
            AnalysisPage::Overview | AnalysisPage::NetwareFlags | AnalysisPage::NetwareLibraries
        ) && let Some(image) = self
            .page_image(dialog.page)
            .filter(|image| netware_header::is_netware(image))
        {
            let module = image.netware.as_ref();
            netware_header::render(frame, area, image, module, self.editor.cursor(), decoder);
            match dialog.page {
                AnalysisPage::NetwareFlags => netware_header::render_flags(frame, area, image),
                AnalysisPage::NetwareLibraries => render_legacy_name_list(
                    frame,
                    area,
                    " Autoload library ",
                    module
                        .into_iter()
                        .flat_map(|module| module.libraries.iter().map(String::as_str)),
                    dialog.selected,
                ),
                _ => {}
            }
            // A tolerant reading (HDR-05) gives the parser's message on the
            // status row unless a key's own message takes it.
            if let Some(inspection) = &image.inspection
                && !(self.show_hex_message && !self.message.is_empty())
            {
                render_inspection_problem(frame, area, inspection);
            }
            return;
        }
        if matches!(
            dialog.page,
            AnalysisPage::NetwareFlags | AnalysisPage::NetwareLibraries
        ) {
            return;
        }
        let title = match dialog.page {
            AnalysisPage::Overview => " Executable headers ",
            AnalysisPage::Regions => " Sections / load regions ",
            AnalysisPage::Fields => " Header fields and backing bytes ",
            AnalysisPage::Slices => " Universal Mach-O slices ",
            AnalysisPage::Structures
            | AnalysisPage::FileLayout
            | AnalysisPage::PeDirectories
            | AnalysisPage::PeResources
            | AnalysisPage::PeResourceStrings
            | AnalysisPage::PeExceptions
            | AnalysisPage::PeRawImports
            | AnalysisPage::NeSegments
            | AnalysisPage::NeFlags
            | AnalysisPage::NeSelfLoader
            | AnalysisPage::NeModules
            | AnalysisPage::DosStubHeader
            | AnalysisPage::NeExports
            | AnalysisPage::NetwareFlags
            | AnalysisPage::NetwareLibraries
            | AnalysisPage::LinearFlags
            | AnalysisPage::LinearObjects
            | AnalysisPage::LinearImports
            | AnalysisPage::LinearExports
            | AnalysisPage::Symbols
            | AnalysisPage::Imports
            | AnalysisPage::Exports
            | AnalysisPage::ElfPrograms
            | AnalysisPage::ElfSections
            | AnalysisPage::ElfLibraries
            | AnalysisPage::SymbolTable
            | AnalysisPage::MachOFlags
            | AnalysisPage::MachOSections
            | AnalysisPage::MachOSegments
            | AnalysisPage::LoadCommands
            | AnalysisPage::MachOSectionFlags
            | AnalysisPage::MachOSegmentFlags
            | AnalysisPage::TeSectionFlags
            | AnalysisPage::Profiles => unreachable!(),
        };
        let keys = " 'N' = symbols, 'T' = structures, 'S' = slices, 'G' = file ranges ";
        let keys = Line::from(keys).centered();
        let content = two_title_dialog(frame, area, 96, 21, title.into(), keys).content;
        let available = content.height.saturating_sub(3) as usize;
        let context = self.editor.decode_context();
        let mode = context
            .mode
            .map_or_else(|| "none".to_owned(), |mode| mode.to_string());
        let source = if context.overridden {
            "override"
        } else {
            "automatic"
        };
        let addressing = if context.raw {
            format!(
                "raw base {:X}",
                context.base.get() / self.editor.address_unit()
            )
        } else {
            self.editor
                .executable()
                .and_then(|image| image.image_base)
                .map_or_else(
                    || "mapped image".to_owned(),
                    |base| format!("image base {:X}", base.get()),
                )
        };
        let mut lines = vec![Line::raw(format!(
            "{mode} / {} / {source} / {addressing}",
            context.endian,
        ))];
        match self.editor.executable() {
            Some(executable) => {
                let entry = executable.entry.map_or_else(
                    || "unavailable".to_owned(),
                    |entry| format!("{:016X}", entry.get()),
                );
                match dialog.page {
                    AnalysisPage::Overview => {
                        if pe_header::is_pe(executable) {
                            lines.push(Line::raw("F10 Dir / F11 Tls / F12 Resour"));
                        }
                        let summary = [
                            format!(
                                "Format {} | machine {} | {} bit | {} endian",
                                executable.format,
                                executable.machine,
                                if executable.bitness == 0 {
                                    "unknown".to_owned()
                                } else {
                                    executable.bitness.to_string()
                                },
                                executable.endian
                            ),
                            format!("Entry VA {entry}"),
                            format!(
                                "Image base {}",
                                executable.image_base.map_or_else(
                                    || "not declared".to_owned(),
                                    |base| format!("{:016X}", base.get())
                                )
                            ),
                            format!(
                                "Image bytes FO {:016X}, size {:X}",
                                executable.slice.offset.get(),
                                executable.slice.len
                            ),
                            format!(
                                "Regions {} | fields {} | structures {} | slices {}",
                                executable.regions.len(),
                                executable.header_field_count(),
                                executable.records.len(),
                                executable.slices.len()
                            ),
                            format!(
                                "Selected slice {} | logical generation {}",
                                executable
                                    .selected_slice
                                    .map_or_else(|| "none".to_owned(), |slice| slice.to_string()),
                                executable.generation
                            ),
                            "F7/F9/N read bounded import/export/symbol tables on request."
                                .to_owned(),
                            "Byte edits do not rebuild headers, checksums, or signatures."
                                .to_owned(),
                            executable.notes.first().map_or_else(String::new, |note| {
                                format!(
                                    "Coverage: {} (--structures lists all notes)",
                                    escaped_text(note)
                                )
                            }),
                        ];
                        lines.extend(summary.into_iter().take(available).map(Line::raw));
                    }
                    page => {
                        let count = self.analysis_count(dialog);
                        let start = dialog.selected.saturating_sub(available.saturating_sub(1));
                        if count == 0 {
                            lines.push(Line::raw("<no entries available>"));
                        }
                        for index in start..count.min(start.saturating_add(available)) {
                            let text = match page {
                                AnalysisPage::Regions => {
                                    let region = &executable.regions[index];
                                    format!(
                                        "{index:>3} {} FO {:X}+{:X} VA {:X}+{:X} {}{}{}",
                                        escaped_text(&region.name),
                                        region.file.offset.get(),
                                        region.file.len,
                                        region.address.get(),
                                        region.memory_size,
                                        if region.readable { 'r' } else { '-' },
                                        if region.writable { 'w' } else { '-' },
                                        if region.executable { 'x' } else { '-' }
                                    )
                                }
                                AnalysisPage::Fields => {
                                    let Some(field_index) = dialog.field_index(index) else {
                                        continue;
                                    };
                                    let Some(field) = executable.header_field(field_index) else {
                                        continue;
                                    };
                                    format!(
                                        "{} = {:X}  FO {:X}+{:X}",
                                        escaped_text(field.name),
                                        field.value,
                                        field.range.offset.get(),
                                        field.range.len
                                    )
                                }
                                AnalysisPage::Slices => {
                                    let slice = &executable.slices[index];
                                    format!(
                                        "{}: {} CPU {:X}/{:X} FO {:X}+{:X}",
                                        slice.index,
                                        slice.machine,
                                        slice.cpu_type,
                                        slice.cpu_subtype,
                                        slice.file.offset.get(),
                                        slice.file.len
                                    )
                                }
                                _ => String::new(),
                            };
                            lines.push(selected_line(text, index == dialog.selected));
                        }
                    }
                }
            }
            None => {
                lines.push(Line::raw("<raw bytes; executable metadata is unavailable>"));
                if let Some(problem) = self.editor.analysis_problem() {
                    lines.push(Line::raw(escaped_text(problem)));
                }
                lines.push(Line::raw(
                    "Ctrl+A selects an explicit decoder and raw address base.",
                ));
            }
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), content);
    }

    /// G: the file ranges table (UX register HDR-03) over the header window.
    fn render_file_layout(&self, frame: &mut Frame<'_>, area: Rect, dialog: &AnalysisDialog) {
        self.render_image_dialog(frame, area, &dialog.header_under());
        let current = dialog
            .layout
            .as_ref()
            .filter(|snapshot| snapshot.is_current(&self.editor))
            .map(FileLayoutSnapshot::layout);
        portable_header::render_file_ranges(frame, area, current, dialog.selected);
    }
}

/// The status row under a tolerant reading (UX register HDR-05): why strict
/// parsing refused the header. The window marks each value that fails its
/// own check.
fn render_inspection_problem(
    frame: &mut Frame<'_>,
    area: Rect,
    inspection: &hiewbie_core::formats::HeaderInspection,
) {
    render_header_message(frame, area, &inspection.problem);
}

/// The name of the selected section when its column cannot show it (HDR-34).
fn cut_section_name(
    image: &Executable,
    page: AnalysisPage,
    selected: usize,
    edit: Option<&pe_edit::SectionEdit>,
) -> Option<String> {
    let (name, cells) = match page {
        AnalysisPage::ElfSections | AnalysisPage::MachOSections => {
            let (name, cells) = portable_header::listed_section_name(image, selected)?;
            (name.to_owned(), cells)
        }
        AnalysisPage::Regions if te_header::is_te_or_object(image) => {
            (te_header::sections(image).get(selected)?.name.clone(), 8)
        }
        AnalysisPage::Regions if pe_header::is_pe(image) => {
            let name = match edit.filter(|edit| edit.table.is_changed()) {
                Some(edit) => edit.name(selected)?,
                None => image.pe_sections().get(selected)?.name.clone(),
            };
            (name, 8)
        }
        _ => return None,
    };
    let shown = escaped_text(&name);
    (Line::raw(shown.as_str()).width() > cells).then_some(name)
}

fn render_header_message(frame: &mut Frame<'_>, area: Rect, text: &str) {
    if area.height < 2 || area.width < 2 {
        return;
    }
    let row = Rect::new(area.x + 1, area.y + area.height - 2, area.width - 1, 1);
    frame.render_widget(ratatui::widgets::Clear, row);
    frame.render_widget(
        Paragraph::new(escaped_text(text)).style(super::render::BASE.fg(Color::Yellow)),
        row,
    );
}

fn selected_line(text: String, selected: bool) -> Line<'static> {
    Line::styled(
        text,
        if selected {
            Style::new().fg(Color::Black).bg(Color::Yellow)
        } else {
            PANEL
        },
    )
}

pub(super) fn parse_base(input: &str) -> Result<u64, String> {
    hiewbie_core::parse_virtual_address(input)
        .map(|address| address.get())
        .map_err(|error| error.to_string())
}
