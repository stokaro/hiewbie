//! Single-file `.hxe` artifacts and their bounded schema 4 declarations.
//! Plugins execute a Core Wasm module; operations and key maps contain only
//! declarative metadata. Proposed edits reach the document only through
//! [`crate::Editor::apply_extension_edit`] after the user confirms them.

mod artifact;
mod grants;

pub use artifact::{
    Artifact, ArtifactIdentity, MANIFEST_SECTION, MAX_ARTIFACT_BYTES, MAX_MODULE_BYTES, pack,
};

use std::cmp::Ordering;

use crate::address_map::{MAX_FORMAT_LABEL, MapCode};
use crate::annotations::AnnotationDialog;
use crate::formats::FileRange;
use crate::instructions::{
    BundleLayout, ContributedArchitecture, ContributedName, ContributedProfile, ElfCode,
    MAX_ADDRESS_BITS, MAX_BUNDLE_SLOTS, MAX_CONTEXT_BYTES, MAX_CONTRIBUTED_INSTRUCTION_BYTES,
    MAX_DECODER_PROFILES, MAX_DECODER_PROFILES_2, MAX_DECODERS, MAX_INSTRUCTION_BYTES,
    MAX_LOCAL_ID_BYTES, MAX_MACHINE_BINDINGS, MIN_ADDRESS_BITS, MachineBinding, MachineFacts,
    MachineFormat, SlotBits, valid_local_id,
};
use crate::patch::hex;
use crate::{
    BookmarkCommand, ByteSource, Command, Document, DocumentRevision, Error, FileNavigation,
    FileOffset, LiteralReplacement, MAX_EDIT_BYTES, ViewControl, ViewMode,
};

pub use grants::{Decision, Grants, MAX_DECISIONS, Permission, SavedDecision, SavedProgram};

pub const MAX_MANIFEST_BYTES: usize = 4096;
pub const MAX_EXTENSION_BYTES: usize = 64 * 1024;
pub const MAX_LOCAL_EXTENSIONS: usize = 80;

/// A command a module attaches to a row of its view. The host runs it once,
/// after the user accepts the row and the view closes. Only these commands are
/// accepted: none changes the document or writes a file without the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowCommand {
    View(ViewMode),
    /// Keep a selected decoder for its checked code ranges. Otherwise use Hex.
    CodeOrHex,
    Member(MemberView),
    MarkBlock,
    References,
    /// Works without the range of the row. The cursor goes to it first, if the
    /// row has one.
    Plain(&'static PlainCommand),
}

/// A separate document, backed by an exact slice or this report's emitted bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberView {
    SliceHex,
    SliceText,
    LogicalHex,
    LogicalText,
}

impl MemberView {
    #[must_use]
    pub const fn logical(self) -> bool {
        matches!(self, Self::LogicalHex | Self::LogicalText)
    }

    #[must_use]
    pub const fn mode(self) -> ViewMode {
        match self {
            Self::SliceHex | Self::LogicalHex => ViewMode::Hex,
            Self::SliceText | Self::LogicalText => ViewMode::Text,
        }
    }
}

/// A command that marks or opens something, and leaves the rest to the user.
#[derive(Debug, Eq, PartialEq)]
pub struct PlainCommand {
    pub name: &'static str,
    description: &'static str,
    pub command: Command,
}

/// The IDs of the command catalog that a row can name without a range.
pub const PLAIN_COMMANDS: &[PlainCommand] = &[
    plain(
        "annotations.open",
        "lists names and comments",
        Command::OpenAnnotations(AnnotationDialog::List),
    ),
    plain(
        "block.export",
        "asks where to write the block",
        Command::ExportBlock,
    ),
    plain(
        "block.resize",
        "moves the nearer end of the block to the cursor",
        Command::ResizeBlock,
    ),
    plain(
        "block.select-all",
        "marks the whole file as a block",
        Command::SelectWholeBlock,
    ),
    plain(
        "bookmark.recall",
        "goes to the current bookmark",
        Command::Bookmark(BookmarkCommand::Recall),
    ),
    plain(
        "file.arguments",
        "lists the files of the command line",
        Command::FileNavigation(FileNavigation::Arguments),
    ),
    plain(
        "file.history",
        "lists the visited files",
        Command::FileNavigation(FileNavigation::History),
    ),
    plain(
        "file.information",
        "shows information about the file",
        Command::ViewControl(ViewControl::FileInformation),
    ),
    plain(
        "macro.open",
        "opens the macros",
        Command::ViewControl(ViewControl::Macros),
    ),
    plain(
        "macro.record",
        "starts or stops the recording of a macro",
        Command::ViewControl(ViewControl::RecordMacro),
    ),
    plain(
        "navigate.open-goto",
        "asks for an address",
        Command::ViewControl(ViewControl::Goto),
    ),
    plain(
        "patch.review",
        "lists the pending changes",
        Command::ReviewPatches,
    ),
    plain(
        "search.open",
        "asks for a pattern to search",
        Command::ViewControl(ViewControl::Search),
    ),
    plain(
        "search.repeat",
        "continues the last search",
        Command::ViewControl(ViewControl::RepeatSearch),
    ),
    plain(
        "tools.calculator",
        "opens the calculator",
        Command::OpenCalculator,
    ),
    plain(
        "tools.strings",
        "opens the list of strings",
        Command::OpenStrings,
    ),
];

const fn plain(name: &'static str, description: &'static str, command: Command) -> PlainCommand {
    PlainCommand {
        name,
        description,
        command,
    }
}

impl RowCommand {
    /// Read the name a module reports: a command ID, with a mode for a view.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "view.set-mode=hex" => Self::View(ViewMode::Hex),
            "view.set-mode=text" => Self::View(ViewMode::Text),
            "view.set-mode=code" => Self::View(ViewMode::Code),
            "view.code-or-hex" => Self::CodeOrHex,
            "member.slice=hex" => Self::Member(MemberView::SliceHex),
            "member.slice=text" => Self::Member(MemberView::SliceText),
            "member.logical=hex" => Self::Member(MemberView::LogicalHex),
            "member.logical=text" => Self::Member(MemberView::LogicalText),
            "block.select-file-range" => Self::MarkBlock,
            "analysis.reference-list" => Self::References,
            _ => {
                let mut commands = PLAIN_COMMANDS.iter();
                Self::Plain(commands.find(|command| command.name == name)?)
            }
        })
    }

    /// Whether a row needs a range for this command.
    #[must_use]
    pub const fn needs_range(self) -> bool {
        !matches!(self, Self::Plain(_))
    }

    /// The name [`Self::parse`] reads.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::View(ViewMode::Hex) => "view.set-mode=hex",
            Self::View(ViewMode::Text) => "view.set-mode=text",
            Self::View(ViewMode::Code) => "view.set-mode=code",
            Self::CodeOrHex => "view.code-or-hex",
            Self::Member(MemberView::SliceHex) => "member.slice=hex",
            Self::Member(MemberView::SliceText) => "member.slice=text",
            Self::Member(MemberView::LogicalHex) => "member.logical=hex",
            Self::Member(MemberView::LogicalText) => "member.logical=text",
            Self::MarkBlock => "block.select-file-range",
            Self::References => "analysis.reference-list",
            Self::Plain(command) => command.name,
        }
    }

    /// What accepting the row does. Frontends show this text beside the
    /// module's own, so a row cannot misname its command.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::View(ViewMode::Hex) => "shows the address in Hex",
            Self::View(ViewMode::Text) => "shows the address in Text",
            Self::View(ViewMode::Code) => "shows the address in Decode",
            Self::CodeOrHex => "keeps Decode for matching code or opens Hex",
            Self::Member(view) if view.logical() => "opens decoded bytes read-only",
            Self::Member(_) => "opens the slice read-only",
            Self::MarkBlock => "marks the range as a block",
            Self::References => "lists references to the address",
            Self::Plain(command) => command.description,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    FirstBlockByte,
    InvertBlock,
}

impl Operation {
    pub const fn description(self) -> &'static str {
        match self {
            Self::FirstBlockByte => "Go to the first byte of the marked block",
            Self::InvertBlock => "Stage a bitwise complement of the marked block",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub operation: Operation,
}

/// Lines of one key map.
pub const MAX_KEY_MAP_LINES: usize = 16;
/// Pairs of one key map, one for each printable ASCII character but the space.
const MAX_KEY_MAP_PAIRS: usize = 94;

/// What a key types while the map is on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyMap {
    pub id: String,
    pub name: String,
    pairs: Vec<(char, char)>,
}

impl KeyMap {
    /// Read `map=KEYS CHARACTERS` lines.
    fn parse(id: &str, name: &str, lines: std::str::Lines<'_>) -> Result<Self, Error> {
        let mut pairs = Vec::with_capacity(MAX_KEY_MAP_PAIRS);
        for (index, line) in lines.enumerate() {
            let (keys, characters) = line
                .strip_prefix("map=")
                .filter(|_| index < MAX_KEY_MAP_LINES)
                .and_then(|map| map.split_once(' '))
                .filter(|(keys, _)| !keys.is_empty())
                .ok_or_else(|| manifest_error("expected 1 to 16 lines of map=KEYS CHARACTERS"))?;
            if keys.len() != characters.chars().count() {
                return Err(manifest_error(
                    "a map line needs as many characters as it has keys",
                ));
            }
            for (key, character) in keys.chars().zip(characters.chars()) {
                if !key.is_ascii_graphic() || !is_printable(character) {
                    return Err(manifest_error(
                        "a map goes from printable ASCII to printable characters",
                    ));
                }
                if pairs.iter().any(|(known, _)| *known == key) {
                    return Err(manifest_error("a map names a key twice"));
                }
                pairs.push((key, character));
            }
        }
        if pairs.is_empty() {
            return Err(manifest_error(
                "expected 1 to 16 lines of map=KEYS CHARACTERS",
            ));
        }
        Ok(Self {
            id: id.into(),
            name: name.into(),
            pairs,
        })
    }

    /// What this key types. A key without a pair types itself.
    pub fn typed(&self, key: char) -> char {
        self.pairs
            .iter()
            .find(|(known, _)| *known == key)
            .map_or(key, |(_, character)| *character)
    }
}

/// Which read-only bytes an analysis module receives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// The finished marked block, up to [`MAX_EXTENSION_BYTES`].
    Block,
    /// Bytes from the cursor, up to [`MAX_EXTENSION_BYTES`] or the end of file.
    Window,
    /// The whole document, which the module reads in bounded pieces.
    Document,
    /// Nothing of the document: the module answers requests of others.
    Request,
}

impl Input {
    pub const fn description(self) -> &'static str {
        match self {
            Self::Block => "Analyze the marked block",
            Self::Window => "Analyze up to 64 KiB from the cursor",
            Self::Document => "Analyze the whole file",
            Self::Request => "Serves other extensions",
        }
    }
}

/// What a module derives from its input besides the report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputKind {
    /// UTF-8 text, such as source code.
    Text,
    /// Any bytes, such as unpacked data.
    Bytes,
}

impl OutputKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Bytes => "bytes",
        }
    }
}

/// The most lines of help a manifest can have.
pub const MAX_HELP_LINES: usize = 24;
/// The most characters in one line of help, which fit an 80-column terminal.
pub const MAX_HELP_CHARS: usize = 62;

/// Whether a character from an extension can be shown as it is. Controls and
/// bidirectional formatting would let it restyle or reorder the row that shows
/// its text.
#[must_use]
pub fn is_printable(character: char) -> bool {
    !character.is_control()
        && !matches!(character, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The most values one module can ask for.
pub const MAX_ARGUMENTS: usize = 4;
/// The longest text of one argument, as entered and as the module gets it.
pub const MAX_ARGUMENT_BYTES: usize = 256;
/// The most texts one argument can offer to choose from.
pub const MAX_CHOICES: usize = 16;
/// The longest choice, which the form of the terminal shows whole.
const MAX_CHOICE_BYTES: usize = 32;
/// The most bytes a module gets from a file the user chose.
pub const MAX_ARGUMENT_FILE_BYTES: usize = 1024 * 1024;
/// The most bytes of a file that a module reads in parts.
pub const MAX_LARGE_FILE_BYTES: usize = 64 * 1024 * 1024;

/// How the text a user enters becomes the bytes a module receives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArgumentKind {
    /// UTF-8 text; may be empty.
    Text,
    /// Pairs of hexadecimal digits, with optional spaces between them.
    Hex,
    /// An unsigned 64-bit number: hexadecimal, or decimal with the suffix t.
    /// The module gets eight bytes, least significant first.
    Number,
    /// The path of a file. The module gets its bytes and not the path.
    File,
    /// As [`Self::File`], with a higher limit. The module reads it in parts.
    LargeFile,
    /// One of the texts the manifest lists. The module gets that text.
    Choice,
}

impl ArgumentKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Hex => "hex",
            Self::Number => "number",
            Self::File => "file",
            Self::LargeFile => "large-file",
            Self::Choice => "choice",
        }
    }

    /// The most bytes of the file that the user names, if it is one.
    pub const fn file_limit(self) -> Option<usize> {
        match self {
            Self::File => Some(MAX_ARGUMENT_FILE_BYTES),
            Self::LargeFile => Some(MAX_LARGE_FILE_BYTES),
            Self::Text | Self::Hex | Self::Number | Self::Choice => None,
        }
    }

    /// What to enter, for the line below the fields.
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Hex => "hex bytes, such as DE AD",
            Self::Number => "hex number, or decimal with t",
            Self::File => "the path of a file, at most 1 MiB",
            Self::LargeFile => "the path of a file, at most 64 MiB",
            Self::Choice => "one of the listed values",
        }
    }
}

/// Why a file that the user named cannot be used.
#[must_use]
pub fn file_too_large(limit: usize) -> String {
    let kib = limit / 1024;
    if kib.is_multiple_of(1024) {
        format!("the file has more than {} MiB", kib / 1024)
    } else {
        format!("the file has more than {kib} KiB")
    }
}

/// A value the user enters before a module runs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Argument {
    pub id: String,
    pub kind: ArgumentKind,
    pub label: String,
    /// The text the field starts with; may be empty.
    pub default: String,
    /// What a [`ArgumentKind::Choice`] offers, in the order of the manifest.
    /// The first one is the default.
    pub choices: Vec<String>,
    /// The user can leave out this file. The module then gets no bytes.
    pub optional: bool,
}

impl Argument {
    /// Read `<id>:<kind>:<label>:<default>`. The default may contain colons.
    /// For a choice it is the list of texts, with `|` between them, and for a
    /// file the word `optional` or nothing.
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(4, ':');
        let id = fields.next().filter(|id| valid_id(id))?;
        let kind = match fields.next()? {
            "text" => ArgumentKind::Text,
            "hex" => ArgumentKind::Hex,
            "number" => ArgumentKind::Number,
            "file" => ArgumentKind::File,
            "large-file" => ArgumentKind::LargeFile,
            "choice" => ArgumentKind::Choice,
            _ => return None,
        };
        let label = fields
            .next()
            .filter(|label| valid_name(label) && label.len() <= 24)?;
        let mut default = fields.next()?;
        let mut choices = Vec::new();
        if kind == ArgumentKind::Choice {
            for choice in default.split('|') {
                let valid = valid_name(choice)
                    && choice.trim() == choice
                    && choice.len() <= MAX_CHOICE_BYTES;
                if !valid || choices.len() == MAX_CHOICES || choices.iter().any(|old| old == choice)
                {
                    return None;
                }
                choices.push(choice.to_owned());
            }
            if choices.len() < 2 {
                return None;
            }
            default = &default[..choices[0].len()];
        }
        let optional = kind.file_limit().is_some() && default == "optional";
        if optional {
            default = "";
        }
        let argument = Self {
            id: id.into(),
            kind,
            label: label.into(),
            default: default.into(),
            choices,
            optional,
        };
        // Only the user names a file: a manifest must not suggest one.
        (default.is_empty() || argument.value(default).is_ok()).then_some(argument)
    }

    /// The bytes the module receives for what the user entered. A frontend
    /// reads a file itself.
    fn value(&self, text: &str) -> Result<Vec<u8>, String> {
        if text.len() > MAX_ARGUMENT_BYTES {
            return Err("longer than 256 bytes".into());
        }
        if text.chars().any(char::is_control) {
            return Err("has a control character".into());
        }
        match self.kind {
            ArgumentKind::Text => Ok(text.as_bytes().to_vec()),
            ArgumentKind::Hex => {
                let digits: Vec<u8> = text.bytes().filter(|&byte| byte != b' ').collect();
                let pairs = digits.chunks(2).map(|pair| {
                    let pair = std::str::from_utf8(pair).ok().filter(|pair| {
                        pair.len() == 2 && pair.bytes().all(|digit| digit.is_ascii_hexdigit())
                    })?;
                    u8::from_str_radix(pair, 16).ok()
                });
                pairs
                    .collect::<Option<Vec<u8>>>()
                    .filter(|bytes| !bytes.is_empty())
                    .ok_or_else(|| "enter pairs of hex digits".into())
            }
            ArgumentKind::Number => crate::offset::parse_number(text.trim())
                .map(|number| number.to_le_bytes().to_vec())
                .map_err(|_| "enter hex, or decimal with t".into()),
            ArgumentKind::File | ArgumentKind::LargeFile if self.optional && text.is_empty() => {
                Ok(Vec::new())
            }
            ArgumentKind::File | ArgumentKind::LargeFile => Err("choose a file".into()),
            ArgumentKind::Choice => {
                if self.choices.iter().any(|choice| choice == text) {
                    Ok(text.as_bytes().to_vec())
                } else {
                    Err(format!("choose {}", self.choices.join(", ")))
                }
            }
        }
    }
}

/// Schema 4 declarations for a WebAssembly analysis module. Analysis reads
/// the selected bytes or the open document only, so it needs no permission.
/// Proposing edits needs the declared edit capability and the user's consent
/// for each proposal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Bound to all installed bytes by [`Artifact::parse`], never declared by a plugin.
    pub identity: ArtifactIdentity,
    pub input: Input,
    /// Declared with `format=` lines: bytes that identify the files this
    /// module shows a view of. The header command opens it for such a file.
    pub formats: Vec<Signature>,
    /// Declared with `reads=names`: the module gets the names and comments on
    /// its input. It only reads them, so it needs no permission.
    pub names: bool,
    /// Declared with `reads=image`: the module gets the file's name, the view
    /// and the sections and addresses of an executable.
    pub image: bool,
    /// Declared with `reads=view`: the module gets the size of the view and
    /// the selected column, and an event when the size changes.
    pub view: bool,
    /// Declared with `http=` lines: the servers the module can send requests
    /// to, each with the user's consent.
    pub origins: Vec<String>,
    /// Declared with `program=` lines: the programs the module can run on this
    /// computer, each with its arguments and the user's consent.
    pub programs: Vec<String>,
    /// Declared with `link=` lines: the servers that the module's rows can
    /// link to. The user sees each link before a browser opens it.
    pub links: Vec<String>,
    /// Declared with `writes=modified-time`: a row can offer a modification
    /// time for the open file, which the user confirms.
    pub modified_time: bool,
    /// Declared with `key=` lines: function keys that do something in the
    /// module's view.
    pub actions: Vec<Action>,
    /// Declared with `capability=`: the module may propose changes.
    pub edits: Option<EditCapability>,
    /// Declared with `storage=private`: the host keeps a small block of data
    /// for this id between runs. No other extension or file is reachable, so
    /// it needs no permission.
    pub storage: bool,
    /// Declared with `output=text` or `output=bytes`: the module derives data
    /// that the user may save. It never chooses a destination itself.
    pub output: Option<OutputKind>,
    /// Declared with `run=long`: the analysis may take minutes. The module
    /// says how far it is, and the user can cancel it at any time.
    pub long: bool,
    /// Declared with `provides=`: what a module with `input=request` does for
    /// other extensions.
    pub provides: Option<Service>,
    /// Declared with `uses=` lines: services of other extensions that this
    /// module calls.
    pub uses: Vec<Service>,
    /// Declared with `help=` lines: what F1 says about this extension.
    pub help: Vec<String>,
    /// Declared with `argument=` lines: values the user enters before a run.
    pub arguments: Vec<Argument>,
    /// Optional declarations for ordinary commands and resident views.
    /// Their absence retains the single analysis invocation contract.
    pub integration: Option<IntegrationManifest>,
    /// Declared with `contributes=` lines and the lines of each point, such as
    /// `decoder=` and `cpu=` (ADR 0015).
    pub contributions: Contributions,
}

/// A point at which a plugin extends the editor itself (ADR 0015).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContributionPoint {
    /// Instructions for the Code view: `contributes=decoder@1` or `@2`.
    Decoder,
    /// Addresses, banks and vectors: `contributes=address-map@2`.
    AddressMap,
    /// The screens of F8: `contributes=format-view@2`.
    FormatView,
    /// Resident views that draw a grid of cells: `contributes=pixels@1`.
    Pixels,
    /// Bytes for one typed instruction of a plugin's decoder:
    /// `contributes=assembler@1`.
    Assembler,
}

impl ContributionPoint {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Decoder => "decoder",
            Self::AddressMap => "address-map",
            Self::FormatView => "format-view",
            Self::Pixels => "pixels",
            Self::Assembler => "assembler",
        }
    }

    /// The versions of this point that the host implements.
    #[must_use]
    pub const fn versions(self) -> &'static [u16] {
        match self {
            Self::Decoder => &[1, 2],
            Self::AddressMap | Self::FormatView => &[2],
            Self::Pixels | Self::Assembler => &[1],
        }
    }

    /// The newest version of this point.
    #[must_use]
    pub fn newest(self) -> u16 {
        self.versions().last().copied().unwrap_or(1)
    }
}

/// One `contributes=<point>@<version>` line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contribution {
    pub point: ContributionPoint,
    pub version: u16,
}

/// A CPU profile of a decoder: `cpu=<decoder>:<profile>:<name>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecoderProfile {
    pub id: String,
    pub name: String,
}

/// An instruction set: `decoder=<id>:<name>:<longest>:<alignment>:<address bits>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecoderDeclaration {
    pub id: String,
    pub name: String,
    /// The most bytes of one instruction, 1 to 15, or to 32 in version 2.
    pub longest: u8,
    /// Bytes of one data row when the decoder cannot run, 1 to `longest`.
    pub alignment: u8,
    /// Width of an address, 8 to 64.
    pub address_bits: u8,
    pub profiles: Vec<DecoderProfile>,
    /// `machine=<decoder>:<elf, pe or macho>:<value>[:<profile>]`, version 2.
    pub machines: Vec<MachineBinding>,
    /// Optional ELF code and metadata restriction, version 2.
    pub elf_code: Option<std::sync::Arc<ElfCode>>,
    /// `odd=<decoder>:<decoder>`, version 2: the ids of the decoders whose
    /// code has odd addresses.
    pub odd: Vec<String>,
    /// `bundle=<decoder>:<bytes>:<first bit>+<bits>,...`, version 2.
    pub bundle: Option<BundleLayout>,
    /// `context=<decoder>:<bytes>`, version 2.
    pub context: Option<u16>,
    /// `config=<decoder>:<argument>`, version 2: the position of the
    /// `argument=` line with the file that the decoder needs.
    pub config: Option<usize>,
    /// `unit=<decoder>:<bytes>`, version 2: the bytes of one address that the
    /// user reads and types, 1 without the line.
    pub unit: u8,
    /// The bytes of one address in a pointer that a program stores: the unit,
    /// or 1 with `unit=<decoder>:<bytes>:1`.
    pub pointer_unit: u8,
}

/// What a `code=` line names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CodeDeclaration {
    /// The id of a `decoder=` line of the same manifest.
    Decoder(String),
    /// `hiewbie.<decoder>`, a decoder of the editor.
    BuiltIn(MapCode),
}

/// An address space: `address-space=<id>:<name>:<address bits>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddressSpaceDeclaration {
    pub id: String,
    pub name: String,
    /// Width of an address, 8 to 64.
    pub address_bits: u8,
    /// The decoder of the `code=` line, which Code uses while
    /// the map applies and the user chose no architecture.
    pub code: Option<CodeDeclaration>,
    /// The format name of the `label=` line, which the Hex title shows as it
    /// shows `PE` or `ELF`.
    pub label: Option<String>,
}

/// What a plugin contributes to the editor itself.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Contributions {
    /// In manifest order, each point once.
    pub points: Vec<Contribution>,
    pub decoders: Vec<DecoderDeclaration>,
    /// The address space of `contributes=address-map@2`.
    pub address_space: Option<AddressSpaceDeclaration>,
}

impl Contributions {
    #[must_use]
    pub fn declares(&self, point: ContributionPoint) -> bool {
        self.version(point).is_some()
    }

    /// The version of `point` that the manifest declares.
    #[must_use]
    pub fn version(&self, point: ContributionPoint) -> Option<u16> {
        self.points
            .iter()
            .find(|declared| declared.point == point)
            .map(|declared| declared.version)
    }

    /// Whether a decoder claims the machine value of a format.
    #[must_use]
    pub fn binds_machines(&self) -> bool {
        self.decoders
            .iter()
            .any(|decoder| !decoder.machines.is_empty())
    }

    /// Whether a decoder claims a file with these header values.
    #[must_use]
    pub fn claims(&self, facts: &MachineFacts) -> bool {
        self.decoders
            .iter()
            .flat_map(|decoder| &decoder.machines)
            .any(|binding| binding.claims(facts))
    }
}

/// Contributions to ordinary editor workflows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IntegrationManifest {
    pub commands: Vec<ExtensionCommand>,
    pub views: Vec<ResidentView>,
}

impl AnalysisManifest {
    /// Why a contributed command cannot use the version 1 analysis entry
    /// point. ABI 2 removes these restrictions; keeping this decision in the
    /// shared manifest model prevents native and browser frontends from
    /// advertising different behavior while that work is in progress.
    #[must_use]
    pub fn legacy_command_blocker(&self, command: &ExtensionCommand) -> Option<&'static str> {
        let integration = self.integration.as_ref()?;
        if integration.commands.len() != 1 {
            return Some("Multiple contributed commands require plugin ABI 2");
        }
        if command.arguments.len() != self.arguments.len()
            || !command
                .arguments
                .iter()
                .copied()
                .eq(0..self.arguments.len())
        {
            return Some("Command-specific argument subsets require plugin ABI 2");
        }
        if integration
            .views
            .iter()
            .any(|view| integration.commands.get(view.command) == Some(command))
        {
            return Some("Resident views require plugin ABI 2");
        }
        None
    }
}

/// Where a contributed command is presented. Every command is also present in
/// the shared command index; the explicit value records the manifest's desired
/// ordinary surfaces.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandPlacement {
    Index,
    Main,
    Context,
}

/// State that must still hold when a contributed command is dispatched.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandApplicability {
    pub document: bool,
    /// `Some(true)` requires a completed block; `Some(false)` requires none.
    pub block: Option<bool>,
    /// Empty means any view mode; otherwise any listed mode is accepted.
    pub modes: Vec<ViewMode>,
    pub format: bool,
    /// `Some(true)` requires writable; `Some(false)` requires read-only.
    pub writable: Option<bool>,
    pub idle: bool,
    pub ready: bool,
}

/// One plugin command. `id` is local to the plugin; [`Self::full_id`] forms
/// the public namespaced command identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionCommand {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Indices into [`AnalysisManifest::arguments`], in declaration order.
    pub arguments: Vec<usize>,
    pub placements: Vec<CommandPlacement>,
    pub applicability: CommandApplicability,
    /// A normalized suggestion. Built-in bindings still win, and a frontend
    /// must diagnose a conflict before binding this chord.
    pub shortcut: Option<String>,
}

impl ExtensionCommand {
    #[must_use]
    pub fn full_id(&self, plugin: &str) -> String {
        format!("extension.{plugin}.{}", self.id)
    }

    /// Why the command is unavailable in this current snapshot. The caller
    /// must build the snapshot again immediately before dispatch.
    #[must_use]
    pub fn unavailable_reason(&self, context: ExtensionCommandContext) -> Option<&'static str> {
        let applies = &self.applicability;
        if applies.document && !context.document {
            return Some("No document is open");
        }
        if applies
            .block
            .is_some_and(|required| required != context.block)
        {
            return Some(if applies.block == Some(true) {
                "Mark a block first"
            } else {
                "Clear the marked block first"
            });
        }
        if !applies.modes.is_empty() && !applies.modes.contains(&context.mode) {
            return Some("This command is not available in the current view");
        }
        if applies.format && !context.format {
            return Some("The open document does not have the required format");
        }
        if applies
            .writable
            .is_some_and(|required| required != context.writable)
        {
            return Some(if applies.writable == Some(true) {
                "The document is read-only"
            } else {
                "This command is only for a read-only document"
            });
        }
        if applies.idle && !context.idle {
            return Some("Finish or cancel the current operation first");
        }
        if applies.ready && !context.ready {
            return Some("A required extension service is unavailable");
        }
        None
    }
}

/// Frontend-independent state used to evaluate a contributed command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtensionCommandContext {
    pub document: bool,
    pub block: bool,
    pub mode: ViewMode,
    pub format: bool,
    pub writable: bool,
    pub idle: bool,
    pub ready: bool,
}

/// Host-rendered content of a resident nonmodal view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResidentViewKind {
    List,
    Structure,
    Map,
    /// A grid of palette indices of `contributes=pixels@1`.
    Pixels,
}

impl ResidentViewKind {
    /// The name in a `view=` line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Structure => "structure",
            Self::Map => "map",
            Self::Pixels => "pixels",
        }
    }
}

/// Context changes a resident view asks to receive. Document closure and the
/// initial snapshot are implicit lifecycle events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextEvent {
    Cursor,
    Selection,
    Revision,
    Mode,
    Focus,
    Size,
}

/// A stateful view owned by a plugin and opened by one of its commands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResidentView {
    pub id: String,
    /// Index into [`IntegrationManifest::commands`].
    pub command: usize,
    pub name: String,
    pub kind: ResidentViewKind,
    pub subscriptions: Vec<ContextEvent>,
}

impl ResidentView {
    #[must_use]
    pub fn full_id(&self, plugin: &str) -> String {
        format!("extension-view.{plugin}.{}", self.id)
    }
}

pub const MAX_EXTENSION_COMMANDS: usize = 8;
pub const MAX_RESIDENT_VIEWS: usize = 4;

fn valid_contribution_text(text: &str, limit: usize) -> bool {
    (1..=limit).contains(&text.len())
        && text.trim() == text
        && text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

fn parse_command_declaration(line: &str, arguments: &[Argument]) -> Option<ExtensionCommand> {
    let mut fields = line.splitn(4, ':');
    let id = fields.next().filter(|id| valid_id(id))?;
    let argument_ids = fields.next()?;
    let name = fields
        .next()
        .filter(|text| valid_contribution_text(text, 40))?;
    let description = fields
        .next()
        .filter(|text| valid_contribution_text(text, 80))?;
    let mut selected = Vec::new();
    if argument_ids != "-" {
        for id in argument_ids.split(',') {
            let index = arguments.iter().position(|argument| argument.id == id)?;
            if selected.contains(&index) {
                return None;
            }
            selected.push(index);
        }
        if selected.is_empty() {
            return None;
        }
    }
    Some(ExtensionCommand {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        arguments: selected,
        placements: Vec::new(),
        applicability: CommandApplicability {
            document: false,
            block: None,
            modes: Vec::new(),
            format: false,
            writable: None,
            idle: false,
            ready: false,
        },
        shortcut: None,
    })
}

fn command_for_line<'a, 'b>(
    line: &'a str,
    commands: &'b mut [ExtensionCommand],
) -> Option<(&'a str, &'b mut ExtensionCommand)> {
    let (id, value) = line.split_once(':')?;
    let command = commands.iter_mut().find(|command| command.id == id)?;
    Some((value, command))
}

fn parse_placements(line: &str, commands: &mut [ExtensionCommand]) -> bool {
    let Some((values, command)) = command_for_line(line, commands) else {
        return false;
    };
    if !command.placements.is_empty() {
        return false;
    }
    command.placements.push(CommandPlacement::Index);
    for value in values.split(',') {
        let placement = match value {
            "index" => CommandPlacement::Index,
            "main" => CommandPlacement::Main,
            "context" => CommandPlacement::Context,
            _ => return false,
        };
        if command.placements.contains(&placement) {
            if placement == CommandPlacement::Index {
                continue;
            }
            return false;
        }
        command.placements.push(placement);
    }
    true
}

fn parse_applicability(line: &str, commands: &mut [ExtensionCommand]) -> bool {
    let Some((values, command)) = command_for_line(line, commands) else {
        return false;
    };
    let state = &mut command.applicability;
    if state.document
        || state.block.is_some()
        || !state.modes.is_empty()
        || state.format
        || state.writable.is_some()
        || state.idle
        || state.ready
    {
        return false;
    }
    for value in values.split(',') {
        match value {
            "document" if !state.document => state.document = true,
            "block" if state.block.is_none() => state.block = Some(true),
            "no-block" if state.block.is_none() => state.block = Some(false),
            "text" if !state.modes.contains(&ViewMode::Text) => state.modes.push(ViewMode::Text),
            "hex" if !state.modes.contains(&ViewMode::Hex) => state.modes.push(ViewMode::Hex),
            "code" if !state.modes.contains(&ViewMode::Code) => state.modes.push(ViewMode::Code),
            "format" if !state.format => state.format = true,
            "writable" if state.writable.is_none() => state.writable = Some(true),
            "read-only" if state.writable.is_none() => state.writable = Some(false),
            "idle" if !state.idle => state.idle = true,
            "ready" if !state.ready => state.ready = true,
            _ => return false,
        }
    }
    true
}

fn valid_shortcut(text: &str) -> bool {
    let mut parts = text.split('+').peekable();
    let mut modifiers = Vec::new();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return (!part.is_empty()
                && part.len() <= 2
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
                || part
                    .strip_prefix('F')
                    .and_then(|slot| slot.parse::<u8>().ok())
                    .is_some_and(|slot| (1..=12).contains(&slot));
        }
        if !matches!(part, "Shift" | "Ctrl" | "Alt") || modifiers.contains(&part) {
            return false;
        }
        modifiers.push(part);
    }
    false
}

fn parse_shortcut(line: &str, commands: &mut [ExtensionCommand]) -> bool {
    let Some((value, command)) = command_for_line(line, commands) else {
        return false;
    };
    if command.shortcut.is_some() || !valid_shortcut(value) {
        return false;
    }
    command.shortcut = Some(value.into());
    true
}

fn parse_view_declaration(line: &str, commands: &[ExtensionCommand]) -> Option<ResidentView> {
    let mut fields = line.splitn(4, ':');
    let id = fields.next().filter(|id| valid_id(id))?;
    let command = fields.next()?;
    let name = fields
        .next()
        .filter(|text| valid_contribution_text(text, 40))?;
    let kind = match fields.next()? {
        "list" => ResidentViewKind::List,
        "structure" => ResidentViewKind::Structure,
        "map" => ResidentViewKind::Map,
        "pixels" => ResidentViewKind::Pixels,
        _ => return None,
    };
    Some(ResidentView {
        id: id.into(),
        command: commands.iter().position(|entry| entry.id == command)?,
        name: name.into(),
        kind,
        subscriptions: Vec::new(),
    })
}

fn parse_subscriptions(line: &str, views: &mut [ResidentView]) -> bool {
    let Some((id, values)) = line.split_once(':') else {
        return false;
    };
    let Some(view) = views.iter_mut().find(|view| view.id == id) else {
        return false;
    };
    if !view.subscriptions.is_empty() {
        return false;
    }
    for value in values.split(',') {
        let event = match value {
            "cursor" => ContextEvent::Cursor,
            "selection" => ContextEvent::Selection,
            "revision" => ContextEvent::Revision,
            "mode" => ContextEvent::Mode,
            "focus" => ContextEvent::Focus,
            "size" => ContextEvent::Size,
            _ => return false,
        };
        if view.subscriptions.contains(&event) {
            return false;
        }
        view.subscriptions.push(event);
    }
    true
}

/// Something one extension does for another one, such as decoding a text.
/// The name and the version say what a request and a reply mean; the host only
/// compares them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Service {
    pub name: String,
    pub version: u16,
}

/// Services one module can use.
pub const MAX_SERVICES: usize = 4;

impl Service {
    /// Read `name:version`.
    fn parse(text: &str) -> Option<Self> {
        let (name, version) = text.split_once(':')?;
        let version = version
            .bytes()
            .all(|digit| digit.is_ascii_digit())
            .then(|| version.parse().ok())
            .flatten()
            .filter(|&version| version != 0)?;
        valid_id(name).then(|| Self {
            name: name.into(),
            version,
        })
    }
}

impl std::fmt::Display for Service {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {}", self.name, self.version)
    }
}

/// Bytes at a file offset that identify a format.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signature {
    pub offset: FileOffset,
    /// The bytes, with 0 in the places of [`Self::any`].
    pub bytes: Vec<u8>,
    /// The places where any byte matches: bit 0 is the first byte.
    pub any: u16,
}

/// Signatures in one manifest.
pub const MAX_SIGNATURES: usize = 4;
/// Bytes of one signature.
pub const MAX_SIGNATURE_BYTES: usize = 16;

impl Signature {
    /// Read `offset:bytes`, both hexadecimal, with `??` for any byte.
    fn parse(text: &str) -> Option<Self> {
        let (offset, digits) = text.split_once(':')?;
        let hexadecimal =
            |text: &str| !text.is_empty() && text.bytes().all(|digit| digit.is_ascii_hexdigit());
        if !hexadecimal(offset)
            || !digits.is_ascii()
            || !digits.len().is_multiple_of(2)
            || digits.len() > 2 * MAX_SIGNATURE_BYTES
        {
            return None;
        }
        let mut signature = Self {
            offset: FileOffset::new(u64::from_str_radix(offset, 16).ok()?),
            bytes: Vec::new(),
            any: 0,
        };
        for place in 0..digits.len() / 2 {
            let byte = &digits[2 * place..2 * place + 2];
            if byte == "??" {
                signature.any |= 1 << place;
                signature.bytes.push(0);
            } else if hexadecimal(byte) {
                signature.bytes.push(u8::from_str_radix(byte, 16).ok()?);
            } else {
                return None;
            }
        }
        // Without a given byte it would match every file that is long enough.
        (signature.any.count_ones() as usize != signature.bytes.len()).then_some(signature)
    }

    /// Whether the document, with pending edits, has these bytes there. A
    /// range that cannot be read does not match.
    pub(crate) fn matches<S: ByteSource>(&self, document: &mut Document<S>) -> bool {
        let mut found = [0; MAX_SIGNATURE_BYTES];
        let found = &mut found[..self.bytes.len()];
        let read = document.read_at(self.offset, found);
        read.is_ok_and(|read| read == found.len())
            && found
                .iter()
                .zip(&self.bytes)
                .enumerate()
                .all(|(place, (found, byte))| self.any >> place & 1 == 1 || found == byte)
    }
}

/// Which changes a module may propose. Every one needs the user's consent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditCapability {
    /// `capability=edit`: other bytes in its input range, in place.
    Overwrite,
    /// `capability=resize`: other bytes for ranges of its input, also more or
    /// fewer than there were, so that what follows moves.
    Resize,
}

impl EditCapability {
    /// What the catalog says about a module without a decision.
    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            Self::Overwrite => "proposes edits",
            Self::Resize => "proposes edits, can resize",
        }
    }
}

impl AnalysisManifest {
    pub(crate) fn recognizes<S: ByteSource>(&self, document: &mut Document<S>) -> bool {
        self.formats
            .iter()
            .any(|signature| signature.matches(document))
    }

    /// Convert what the user entered, one text for each argument. An error
    /// carries the index of the argument to correct.
    ///
    /// `read_file` returns the bytes of the file named for the argument with
    /// this index, or [`file_too_large`] for a file above the limit it gets.
    pub fn argument_values(
        &self,
        texts: &[String],
        read_file: &mut impl FnMut(usize, &str, usize) -> Result<Vec<u8>, String>,
    ) -> Result<Vec<Vec<u8>>, (usize, String)> {
        if texts.len() != self.arguments.len() {
            return Err((0, "the extension needs other arguments now".into()));
        }
        self.arguments
            .iter()
            .zip(texts)
            .enumerate()
            .map(|(index, (argument, text))| {
                match argument.kind.file_limit().filter(|_| !text.is_empty()) {
                    Some(limit) => read_file(index, text, limit).and_then(|bytes| {
                        if bytes.len() > limit {
                            return Err(file_too_large(limit));
                        }
                        Ok(bytes)
                    }),
                    None => argument.value(text),
                }
                .map_err(|error| (index, format!("{}: {error}", argument.label)))
            })
            .collect()
    }

    /// The values of a command that takes none: what the manifest gives for
    /// each argument. `None` if the user has to enter something.
    #[must_use]
    pub fn values_without_form(&self, command: &ExtensionCommand) -> Option<Vec<Vec<u8>>> {
        if !command.arguments.is_empty() {
            return None;
        }
        self.argument_values(&self.default_arguments(), &mut |_, _, _| {
            Err("the user names this file".into())
        })
        .ok()
    }

    /// What a function key of the view does, if the manifest names the key.
    #[must_use]
    pub fn action(&self, key: ActionKey) -> Option<&Action> {
        self.actions.iter().find(|action| action.key == key)
    }

    /// This manifest with only the argument that `action` asks for, so a form
    /// can ask for it alone. `None` if the key asks for nothing.
    #[must_use]
    pub fn asking(&self, action: &Action) -> Option<Self> {
        let argument = self.arguments.get(action.asks?)?.clone();
        Some(Self {
            arguments: vec![argument],
            ..self.clone()
        })
    }

    /// The architectures of the `decoder=` lines, named `<plugin>.<decoder>`.
    #[must_use]
    pub fn architectures(&self) -> Vec<ContributedArchitecture> {
        let version = self
            .contributions
            .version(ContributionPoint::Decoder)
            .unwrap_or(1);
        self.contributions
            .decoders
            .iter()
            .enumerate()
            .filter_map(|(index, decoder)| {
                let name = ContributedName::architecture(&self.id, &decoder.id)?;
                Some(ContributedArchitecture {
                    version,
                    name,
                    title: decoder.name.clone(),
                    index,
                    longest: decoder.longest,
                    alignment: decoder.alignment,
                    address_bits: decoder.address_bits,
                    profiles: decoder
                        .profiles
                        .iter()
                        .filter_map(|profile| {
                            Some(ContributedProfile {
                                name: name.profile(&profile.id)?,
                                title: profile.name.clone(),
                            })
                        })
                        .collect(),
                    machines: decoder.machines.clone(),
                    elf_code: decoder.elf_code.clone(),
                    odd: decoder
                        .odd
                        .iter()
                        .filter_map(|id| ContributedName::architecture(&self.id, id))
                        .collect(),
                    even: self
                        .contributions
                        .decoders
                        .iter()
                        .find(|other| other.odd.contains(&decoder.id))
                        .and_then(|other| ContributedName::architecture(&self.id, &other.id)),
                    bundle: decoder.bundle.clone(),
                    context: decoder.context,
                    config: decoder
                        .config
                        .and_then(|index| self.arguments.get(index))
                        .map(|argument| argument.label.clone()),
                    unit: decoder.unit,
                    pointer_unit: decoder.pointer_unit,
                })
            })
            .collect()
    }

    /// The address space of the `address-space=` line, named
    /// `<plugin>.<space>`, with the plugin's `format=` signatures.
    #[must_use]
    pub fn address_spaces(&self) -> Vec<crate::address_map::ContributedAddressSpace> {
        self.contributions
            .address_space
            .iter()
            .filter_map(|space| {
                Some(crate::address_map::ContributedAddressSpace {
                    name: ContributedName::architecture(&self.id, &space.id)?,
                    title: space.name.clone(),
                    address_bits: space.address_bits,
                    signatures: self.formats.clone(),
                    code: match space.code.as_ref() {
                        Some(CodeDeclaration::Decoder(code)) => {
                            ContributedName::architecture(&self.id, code).map(MapCode::contributed)
                        }
                        Some(CodeDeclaration::BuiltIn(code)) => Some(*code),
                        None => None,
                    },
                    label: space.label.clone(),
                })
            })
            .collect()
    }

    /// The F8 view of a `contributes=format-view` line, named by the plugin
    /// id, with the plugin's `format=` signatures.
    #[must_use]
    pub fn format_view(&self) -> Option<crate::format_view::ContributedFormatView> {
        if !self.contributions.declares(ContributionPoint::FormatView) {
            return None;
        }
        Some(crate::format_view::ContributedFormatView {
            plugin: ContributedName::plugin_id(&self.id)?,
            title: self.name.clone(),
            signatures: self.formats.clone(),
        })
    }

    /// The resident views of the kind `pixels`, named `<plugin>.<view>`,
    /// with the plugin's `format=` signatures.
    #[must_use]
    pub fn pixel_views(&self) -> Vec<crate::pixels::ContributedPixelView> {
        if !self.contributions.declares(ContributionPoint::Pixels) {
            return Vec::new();
        }
        let views = self
            .integration
            .iter()
            .flat_map(|integration| &integration.views);
        views
            .filter(|view| view.kind == ResidentViewKind::Pixels)
            .filter_map(|view| {
                Some(crate::pixels::ContributedPixelView {
                    name: ContributedName::architecture(&self.id, &view.id)?,
                    title: view.name.clone(),
                    signatures: self.formats.clone(),
                })
            })
            .collect()
    }

    /// What a run does besides analyzing, for the catalog: ` · ` and a list,
    /// or nothing.
    #[must_use]
    pub fn traits(&self) -> String {
        let traits: Vec<&str> = [
            (!self.contributions.decoders.is_empty(), "decodes code"),
            (
                self.contributions.declares(ContributionPoint::Assembler),
                "assembles code",
            ),
            (self.contributions.address_space.is_some(), "maps addresses"),
            (self.format_view().is_some(), "shows F8 pages"),
            (
                self.contributions.declares(ContributionPoint::Pixels),
                "draws pixels",
            ),
            (
                !self.formats.is_empty()
                    && self.format_view().is_none()
                    && !self.contributions.declares(ContributionPoint::Pixels),
                "opens with F8",
            ),
            (self.names, "reads names"),
            (self.image, "reads sections"),
            (self.view, "fits the window"),
            (self.storage, "keeps data"),
            (self.output.is_some(), "has output"),
            (self.long, "can take minutes"),
            (!self.uses.is_empty(), "uses a service"),
            (!self.origins.is_empty(), "sends requests"),
            (!self.programs.is_empty(), "runs programs"),
            (!self.links.is_empty(), "has links"),
            (self.modified_time, "sets the time"),
            (!self.arguments.is_empty(), "has values"),
        ]
        .into_iter()
        .filter_map(|(present, name)| present.then_some(name))
        .collect();
        if traits.is_empty() {
            String::new()
        } else {
            format!(" · {}", traits.join(", "))
        }
    }

    /// What the user decides about, for a message that it asks again.
    #[must_use]
    pub fn protected_effects(&self) -> String {
        let effects: Vec<&str> = [
            (self.edits.is_some(), "applying edits"),
            (!self.origins.is_empty(), "sending requests"),
            (!self.programs.is_empty(), "running programs"),
        ]
        .into_iter()
        .filter_map(|(declared, effect)| declared.then_some(effect))
        .collect();
        effects.join(" or ")
    }

    /// Whether a run can stop for a decision of the user.
    #[must_use]
    pub fn asks_during_run(&self) -> bool {
        !self.origins.is_empty() || !self.programs.is_empty()
    }

    /// Whether there can be decisions about this module.
    #[must_use]
    pub fn needs_decisions(&self) -> bool {
        self.edits.is_some() || self.asks_during_run()
    }

    /// The texts the fields start with.
    pub fn default_arguments(&self) -> Vec<String> {
        self.arguments
            .iter()
            .map(|argument| argument.default.clone())
            .collect()
    }

    /// The host-computed digest of the complete installed artifact.
    pub fn sha256_text(&self) -> String {
        hex(&self.identity.sha256)
    }

    /// Check that the supplied immutable artifact has these exact declarations
    /// and identity. Parsing source alone never authorizes executable bytes.
    pub fn verify_artifact(&self, bytes: &[u8]) -> Result<(), Error> {
        match Artifact::parse(bytes)?.descriptor {
            Descriptor::Analysis(manifest) if manifest.as_ref() == self => Ok(()),
            _ => Err(manifest_error(
                "artifact does not match the loaded declarations and identity",
            )),
        }
    }
}

/// Any kind of manifest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Descriptor {
    Operation(Manifest),
    Keys(KeyMap),
    Analysis(Box<AnalysisManifest>),
}

impl Descriptor {
    pub fn id(&self) -> &str {
        match self {
            Self::Operation(manifest) => &manifest.id,
            Self::Keys(map) => &map.id,
            Self::Analysis(manifest) => &manifest.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Operation(manifest) => &manifest.name,
            Self::Keys(map) => &map.name,
            Self::Analysis(manifest) => &manifest.name,
        }
    }

    /// Parse schema 4 source declarations. Installed extensions must instead
    /// enter through [`Artifact::parse`], which binds the complete binary.
    pub fn parse(input: &str) -> Result<Self, Error> {
        if input.len() > MAX_MANIFEST_BYTES {
            return Err(Error::LimitExceeded {
                resource: "extension manifest",
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let mut lines = input.lines();
        match lines.next() {
            Some("hiewbie-extension 4") => {}
            Some(line) if line.starts_with("hiewbie-extension ") => {
                return Err(manifest_error(
                    "unsupported version; expected hiewbie-extension 4",
                ));
            }
            _ => return Err(manifest_error("missing hiewbie-extension 4 header")),
        }
        match lines.next() {
            Some("kind=plugin") => parse_analysis(input).map(Box::new).map(Self::Analysis),
            Some("kind=operation") => parse_data(input, false),
            Some("kind=key-map") => parse_data(input, true),
            _ => Err(manifest_error(
                "expected kind=plugin, kind=operation or kind=key-map",
            )),
        }
    }
}

fn manifest_error(message: &str) -> Error {
    Error::Analysis(format!("Extension manifest: {message}"))
}

/// The optional lines of an analysis manifest after `input=`, in their order.
const OPTIONAL_LINES: [&str; 34] = [
    "provides",
    "format",
    "contributes",
    "decoder",
    "cpu",
    "machine",
    "odd",
    "bundle",
    "context",
    "unit",
    "elf-code",
    "address-space",
    "code",
    "label",
    "reads",
    "storage",
    "output",
    "run",
    "uses",
    "argument",
    "config",
    "http",
    "link",
    "program",
    "key",
    "asks",
    "command",
    "placement",
    "applies",
    "shortcut",
    "view",
    "subscribe",
    "writes",
    "capability",
];

/// Why the line that follows all known ones cannot be there.
fn misplaced_line(line: &str) -> Error {
    let key = line.split('=').next().unwrap_or_default();
    match OPTIONAL_LINES.iter().position(|known| *known == key) {
        Some(index) if index + 1 < OPTIONAL_LINES.len() => manifest_error(&format!(
            "{key}= is there twice, or after a line that it must precede, such as {}=",
            OPTIONAL_LINES[index + 1]
        )),
        Some(_) => manifest_error("a module has one capability= line"),
        None => manifest_error("unexpected extra line"),
    }
}

/// Read `key=value` lines in a fixed order.
fn field<'a>(lines: &mut std::str::Lines<'a>, key: &str) -> Option<&'a str> {
    lines.next()?.strip_prefix(key)?.strip_prefix('=')
}

/// A lowercase hexadecimal SHA-256.
fn parse_digest(hash: &str) -> Option<[u8; 32]> {
    if hash.len() != 64 {
        return None;
    }
    let mut digest = [0; 32];
    for (index, pair) in hash.as_bytes().chunks(2).enumerate() {
        let text = std::str::from_utf8(pair).ok()?;
        if text.bytes().any(|b| b.is_ascii_uppercase()) {
            return None;
        }
        digest[index] = u8::from_str_radix(text, 16).ok()?;
    }
    Some(digest)
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Servers one module can send requests to.
pub const MAX_ORIGINS: usize = 8;
const MAX_ORIGIN_BYTES: usize = 128;

/// Whether the text is a scheme, a host and an optional port, as a browser
/// writes an origin. Requests leave this computer only over HTTPS.
fn valid_origin(text: &str) -> bool {
    let (host, default_port) = match (text.strip_prefix("https://"), text.strip_prefix("http://")) {
        (Some(host), _) => (host, "443"),
        (None, Some(host)) => (host, "80"),
        (None, None) => return false,
    };
    let (host, port) = match host.strip_prefix("[::1]") {
        Some("") => ("[::1]", None),
        Some(port) => match port.strip_prefix(':') {
            Some(port) => ("[::1]", Some(port)),
            None => return false,
        },
        None => host
            .split_once(':')
            .map_or((host, None), |(host, port)| (host, Some(port))),
    };
    let valid_port = port.is_none_or(|port| {
        port != default_port
            && !port.starts_with('0')
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && port.parse::<u16>().is_ok()
    });
    let here = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    let name = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    });
    text.len() <= MAX_ORIGIN_BYTES && valid_port && (here || (name && text.starts_with("https://")))
}

/// Programs one module can run.
pub const MAX_PROGRAMS: usize = 4;
/// So that a question of the editor shows all of it.
const MAX_COMMAND_BYTES: usize = 224;

/// The word of a `program=` line that stands for a copy of the open file.
pub const DOCUMENT_WORD: &str = "{document}";

/// Whether the text is the bare name of a program and its arguments, with one
/// space between them. A name with a path could be a file that came with the
/// module or the open file.
fn valid_command(text: &str) -> bool {
    let name = text.split(' ').next().unwrap_or_default();
    let mut lower = name.to_ascii_lowercase();
    lower.drain(..lower.rfind('.').unwrap_or(lower.len()));
    text.len() <= MAX_COMMAND_BYTES
        && text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
        && text.split(' ').all(|word| !word.is_empty())
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
        // Windows adds this itself, and it runs other kinds in a shell.
        && !matches!(lower.as_str(), ".exe" | ".com" | ".bat" | ".cmd")
}

/// Function keys one view can use for actions of its own.
pub const MAX_ACTIONS: usize = 8;
/// A slot of the function key bar has room for this.
const MAX_ACTION_LABEL: usize = 6;
/// What fits into a row of the help next to the key and the label.
const MAX_ACTION_HELP: usize = 48;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyLayer {
    Plain,
    Shift,
    Ctrl,
    Alt,
}

/// A function key that the editor leaves to the view of a module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionKey {
    layer: KeyLayer,
    slot: u8,
}

impl ActionKey {
    /// `None` for a key that the editor uses itself over results.
    #[must_use]
    pub fn new(layer: KeyLayer, slot: u8) -> Option<Self> {
        matches!(slot, 5 | 6 | 7 | 9).then_some(Self { layer, slot })
    }

    /// Read a name such as `F5` or `Shift+F5`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        let (layer, key) = match name.split_once('+') {
            None => (KeyLayer::Plain, name),
            Some(("Shift", key)) => (KeyLayer::Shift, key),
            Some(("Ctrl", key)) => (KeyLayer::Ctrl, key),
            Some(("Alt", key)) => (KeyLayer::Alt, key),
            Some(_) => return None,
        };
        match key.as_bytes() {
            [b'F', slot @ b'1'..=b'9'] => Self::new(layer, slot - b'0'),
            _ => None,
        }
    }

    #[must_use]
    pub const fn layer(self) -> KeyLayer {
        self.layer
    }

    #[must_use]
    pub const fn slot(self) -> u8 {
        self.slot
    }

    /// The number that the module gets: the number of the key, and 256, 512,
    /// 768 or 1024 for no modifier, Shift, Ctrl and Alt. Characters are below.
    #[must_use]
    pub const fn code(self) -> i32 {
        let layer = match self.layer {
            KeyLayer::Plain => 1,
            KeyLayer::Shift => 2,
            KeyLayer::Ctrl => 3,
            KeyLayer::Alt => 4,
        };
        layer * 256 + self.slot as i32
    }
}

/// The name [`ActionKey::parse`] reads.
impl std::fmt::Display for ActionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let layer = match self.layer {
            KeyLayer::Plain => "",
            KeyLayer::Shift => "Shift+",
            KeyLayer::Ctrl => "Ctrl+",
            KeyLayer::Alt => "Alt+",
        };
        write!(f, "{layer}F{}", self.slot)
    }
}

/// What a function key does in the view of a module. The module only gets the
/// key; the editor shows the label and the description.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Action {
    pub key: ActionKey,
    pub label: String,
    pub description: String,
    /// The argument that the user enters again before the module gets the key,
    /// from an `asks=` line.
    pub asks: Option<usize>,
}

impl Action {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(3, ':');
        let key = ActionKey::parse(fields.next()?)?;
        let mut text = |limit: usize| {
            fields
                .next()
                .filter(|text| {
                    (1..=limit).contains(&text.len())
                        && text.trim() == *text
                        && text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
                })
                .map(str::to_owned)
        };
        Some(Self {
            key,
            label: text(MAX_ACTION_LABEL)?,
            description: text(MAX_ACTION_HELP)?,
            asks: None,
        })
    }
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 40 && name.bytes().all(|b| (b' '..=b'~').contains(&b))
}

/// The `help=` lines at the end of a manifest, and what comes before them.
fn split_help(input: &str) -> Result<(&str, Vec<String>), Error> {
    let Some(start) = input.find("\nhelp=") else {
        return Ok((input, Vec::new()));
    };
    let (rest, lines) = input.split_at(start + 1);
    let mut help = Vec::new();
    for line in lines.lines() {
        let text = line
            .strip_prefix("help=")
            .ok_or_else(|| manifest_error("the help= lines come last"))?;
        if help.len() == MAX_HELP_LINES {
            return Err(manifest_error("a manifest can have 24 lines of help"));
        }
        if text.chars().count() > MAX_HELP_CHARS || !text.chars().all(is_printable) {
            return Err(manifest_error(
                "a line of help has up to 62 printable characters",
            ));
        }
        help.push(text.to_owned());
    }
    Ok((rest, help))
}

fn parse_analysis(input: &str) -> Result<AnalysisManifest, Error> {
    let (input, help) = split_help(input)?;
    let mut lines = input.lines();
    lines.next();
    lines.next();
    let id = field(&mut lines, "id")
        .filter(|id| valid_id(id))
        .ok_or_else(|| manifest_error("expected a lowercase ASCII id of 1 to 32 characters"))?;
    let name = field(&mut lines, "name")
        .filter(|name| valid_name(name))
        .ok_or_else(|| manifest_error("expected a printable ASCII name of 1 to 40 characters"))?;
    let version = field(&mut lines, "version")
        .filter(|version| {
            !version.is_empty()
                && version.len() <= 16
                && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && !version.starts_with('.')
                && !version.ends_with('.')
        })
        .ok_or_else(|| {
            manifest_error("expected a dotted numeric version of up to 16 characters")
        })?;
    let input = match field(&mut lines, "input") {
        Some("block") => Input::Block,
        Some("window") => Input::Window,
        Some("document") => Input::Document,
        Some("request") => Input::Request,
        _ => {
            return Err(manifest_error(
                "expected input=block, input=window, input=document or input=request",
            ));
        }
    };
    let mut line = lines.next();
    let provides = match line.and_then(|line| line.strip_prefix("provides=")) {
        Some(_) if input != Input::Request => {
            return Err(manifest_error("provides= needs input=request"));
        }
        Some(service) => {
            // A service only answers requests. With anything else it could do
            // more than the extension that calls it.
            if lines.next().is_some() {
                return Err(manifest_error("a service has no lines after provides="));
            }
            line = None;
            Some(Service::parse(service).ok_or_else(|| {
                manifest_error("expected provides=name:version with a version from 1")
            })?)
        }
        None if input == Input::Request => {
            return Err(manifest_error("input=request needs a provides= line"));
        }
        None => None,
    };
    let mut formats = Vec::new();
    while let Some(signature) = line.and_then(|line| line.strip_prefix("format=")) {
        line = lines.next();
        if input != Input::Document {
            return Err(manifest_error("format= needs input=document"));
        }
        if formats.len() == MAX_SIGNATURES {
            return Err(manifest_error("a module can name 4 signatures"));
        }
        formats.push(Signature::parse(signature).ok_or_else(|| {
            manifest_error(
                "expected format=offset:bytes with up to 16 hexadecimal bytes, ?? for any byte",
            )
        })?);
    }
    let mut contributions = parse_contributions(&mut line, &mut lines)?;
    if contributions.declares(ContributionPoint::AddressMap) && input != Input::Document {
        return Err(manifest_error(
            "contributes=address-map needs input=document: the map reads the document",
        ));
    }
    // The view has its own exports for keys, values and edits, so the lines
    // for arguments and output belong to the command of the module.
    let format_view = contributions.declares(ContributionPoint::FormatView);
    if format_view && input != Input::Document {
        return Err(manifest_error(
            "contributes=format-view needs input=document: the screens read the document",
        ));
    }
    let pixels = contributions.declares(ContributionPoint::Pixels);
    if pixels && input != Input::Document {
        return Err(manifest_error(
            "contributes=pixels@1 needs input=document: the view reads the document",
        ));
    }
    let mut reads = |kind| {
        let present = line.and_then(|line| line.strip_prefix("reads=")) == Some(kind);
        if present {
            line = lines.next();
        }
        present
    };
    let names = reads("names");
    let image = reads("image");
    let view = reads("view");
    if line.is_some_and(|line| line.starts_with("reads=")) {
        return Err(manifest_error(
            "expected reads=names, then reads=image, then reads=view",
        ));
    }
    let storage = match line {
        Some("storage=private") => {
            line = lines.next();
            true
        }
        Some(line) if line.starts_with("storage=") => {
            return Err(manifest_error("the only storage is private"));
        }
        _ => false,
    };
    let output = match line.and_then(|line| line.strip_prefix("output=")) {
        None => None,
        Some(kind) => {
            line = lines.next();
            Some(match kind {
                "text" => OutputKind::Text,
                "bytes" => OutputKind::Bytes,
                _ => return Err(manifest_error("expected output=text or output=bytes")),
            })
        }
    };
    let long = match line {
        Some("run=long") => {
            line = lines.next();
            true
        }
        Some(line) if line.starts_with("run=") => {
            return Err(manifest_error("the only run= line is run=long"));
        }
        _ => false,
    };
    let mut uses = Vec::<Service>::new();
    while let Some(service) = line.and_then(|line| line.strip_prefix("uses=")) {
        line = lines.next();
        let service = Service::parse(service)
            .filter(|service| uses.iter().all(|other| other.name != service.name))
            .ok_or_else(|| manifest_error("expected uses=name:version with a new name"))?;
        if uses.len() == MAX_SERVICES {
            return Err(manifest_error("a module can use 4 services"));
        }
        uses.push(service);
    }
    let mut arguments = Vec::<Argument>::new();
    while let Some(argument) = line.and_then(|line| line.strip_prefix("argument=")) {
        line = lines.next();
        let argument = Argument::parse(argument)
            .filter(|argument| arguments.iter().all(|other| other.id != argument.id))
            .ok_or_else(|| {
                manifest_error("expected argument=id:kind:label:default with a new id")
            })?;
        if arguments.len() == MAX_ARGUMENTS {
            return Err(manifest_error("a module can ask for 4 arguments"));
        }
        arguments.push(argument);
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("config=")) {
        let named = quoted(line.unwrap_or_default());
        line = lines.next();
        if contributions
            .version(ContributionPoint::Decoder)
            .is_none_or(|version| version < 2)
        {
            return Err(manifest_error(&format!(
                "{named}: a config= line needs contributes=decoder@2 before it"
            )));
        }
        parse_config(text, &mut contributions.decoders, &arguments)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    let mut servers = |prefix| {
        let mut origins = Vec::<String>::new();
        while let Some(origin) = line.and_then(|line| line.strip_prefix(prefix)) {
            line = lines.next();
            if !valid_origin(origin) || origins.iter().any(|other| other == origin) {
                return Err(manifest_error(
                    "expected a new http= or link= with https://host, or with this computer",
                ));
            }
            if origins.len() == MAX_ORIGINS {
                return Err(manifest_error("a module can name 8 servers"));
            }
            origins.push(origin.into());
        }
        Ok(origins)
    };
    let origins = servers("http=")?;
    let links = servers("link=")?;
    let mut programs = Vec::<String>::new();
    while let Some(command) = line.and_then(|line| line.strip_prefix("program=")) {
        line = lines.next();
        if !valid_command(command) || programs.iter().any(|other| other == command) {
            return Err(manifest_error(
                "expected a new program=name with arguments, without a path or .exe",
            ));
        }
        if programs.len() == MAX_PROGRAMS {
            return Err(manifest_error("a module can run 4 programs"));
        }
        programs.push(command.into());
    }
    if input != Input::Document
        && programs
            .iter()
            .any(|command| command.contains(DOCUMENT_WORD))
    {
        return Err(manifest_error(
            "a program= line with {document} needs input=document",
        ));
    }
    let mut actions = Vec::<Action>::new();
    while let Some(action) = line.and_then(|line| line.strip_prefix("key=")) {
        if format_view {
            return Err(manifest_error(
                "a format view takes no key= lines: its screens name their own keys",
            ));
        }
        line = lines.next();
        let action = Action::parse(action)
            .filter(|action| actions.iter().all(|other| other.key != action.key))
            .ok_or_else(|| {
                manifest_error(
                    "expected key=F5:label:description with a new key out of F5, F6, F7 and F9",
                )
            })?;
        if actions.len() == MAX_ACTIONS {
            return Err(manifest_error("a view can have 8 keys"));
        }
        actions.push(action);
    }
    while let Some(asks) = line.and_then(|line| line.strip_prefix("asks=")) {
        line = lines.next();
        let (key, id) = asks.split_once(':').unwrap_or_default();
        let action = ActionKey::parse(key)
            .and_then(|key| actions.iter_mut().find(|action| action.key == key))
            .filter(|action| action.asks.is_none());
        let argument = arguments
            .iter()
            .position(|argument| argument.id == id && argument.kind.file_limit().is_none());
        match (action, argument) {
            (Some(action), Some(argument)) => action.asks = Some(argument),
            _ => {
                return Err(manifest_error(
                    "expected asks=F5:id with a key of a key= line and an argument that is no file",
                ));
            }
        }
    }
    let integration = if line.is_some_and(|line| line.starts_with("command=")) {
        let mut commands = Vec::<ExtensionCommand>::new();
        while let Some(command) = line.and_then(|line| line.strip_prefix("command=")) {
            line = lines.next();
            let command = parse_command_declaration(command, &arguments)
                .filter(|command| commands.iter().all(|other| other.id != command.id))
                .ok_or_else(|| {
                    manifest_error(
                        "expected command=id:arguments:name:description with a new local id",
                    )
                })?;
            if commands.len() == MAX_EXTENSION_COMMANDS {
                return Err(manifest_error("a module can contribute 8 commands"));
            }
            commands.push(command);
        }
        if commands.is_empty() {
            return Err(manifest_error(
                "integrated declarations need at least one command= line",
            ));
        }
        while let Some(placement) = line.and_then(|line| line.strip_prefix("placement=")) {
            line = lines.next();
            if !parse_placements(placement, &mut commands) {
                return Err(manifest_error(
                    "expected one placement=id:index,main,context line for each command",
                ));
            }
        }
        if commands.iter().any(|command| command.placements.is_empty()) {
            return Err(manifest_error("each command needs one placement= line"));
        }
        while let Some(applies) = line.and_then(|line| line.strip_prefix("applies=")) {
            line = lines.next();
            if !parse_applicability(applies, &mut commands) {
                return Err(manifest_error(
                    "expected one applies=id:document,block,text,hex,code,format,writable,read-only,idle,ready line for each command",
                ));
            }
        }
        if commands.iter().any(|command| {
            let state = &command.applicability;
            !state.document
                && state.block.is_none()
                && state.modes.is_empty()
                && !state.format
                && state.writable.is_none()
                && !state.idle
                && !state.ready
        }) {
            return Err(manifest_error("each command needs one applies= line"));
        }
        if commands
            .iter()
            .any(|command| command.applicability.format && formats.is_empty())
        {
            return Err(manifest_error("applies=format needs a format= line"));
        }
        while let Some(shortcut) = line.and_then(|line| line.strip_prefix("shortcut=")) {
            line = lines.next();
            if !parse_shortcut(shortcut, &mut commands) {
                return Err(manifest_error(
                    "expected shortcut=id:Chord with a command and a normalized new chord",
                ));
            }
        }
        for (index, command) in commands.iter().enumerate() {
            if command.shortcut.as_ref().is_some_and(|shortcut| {
                commands[..index]
                    .iter()
                    .any(|other| other.shortcut.as_ref() == Some(shortcut))
            }) {
                return Err(manifest_error(
                    "two commands in one manifest cannot suggest the same shortcut",
                ));
            }
        }
        let mut views = Vec::<ResidentView>::new();
        while let Some(view) = line.and_then(|line| line.strip_prefix("view=")) {
            let named = quoted(line.unwrap_or_default());
            line = lines.next();
            let view = parse_view_declaration(view, &commands)
                .filter(|view| {
                    views.iter().all(|other| other.id != view.id)
                        && commands.iter().all(|command| command.id != view.id)
                })
                .ok_or_else(|| {
                    manifest_error("expected view=id:command:name:list|structure|map|pixels")
                })?;
            if views.len() == MAX_RESIDENT_VIEWS {
                return Err(manifest_error("a module can contribute 4 resident views"));
            }
            if view.kind == ResidentViewKind::Pixels {
                if !pixels {
                    return Err(manifest_error(&format!(
                        "{named}: a pixels view needs contributes=pixels@1"
                    )));
                }
                // The view is `<plugin>.<view>` in analysis.set-pixel-view.
                if !valid_local_id(&view.id) {
                    return Err(manifest_error(&format!(
                        "{named}: a pixels view id has 1 to {MAX_LOCAL_ID_BYTES} lowercase letters, digits or hyphens"
                    )));
                }
            }
            views.push(view);
        }
        while let Some(subscribe) = line.and_then(|line| line.strip_prefix("subscribe=")) {
            line = lines.next();
            if !parse_subscriptions(subscribe, &mut views) {
                return Err(manifest_error(
                    "expected one subscribe=id:cursor,selection,revision,mode,focus,size line for each view",
                ));
            }
        }
        if views.iter().any(|view| view.subscriptions.is_empty()) && !views.is_empty() {
            return Err(manifest_error(
                "each resident view needs one nonempty subscribe= line",
            ));
        }
        Some(IntegrationManifest { commands, views })
    } else {
        if line.is_some_and(|line| {
            [
                "command=",
                "placement=",
                "applies=",
                "shortcut=",
                "view=",
                "subscribe=",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        }) {
            return Err(manifest_error(
                "integrated declarations need a command= line first",
            ));
        }
        None
    };
    let pixel_views = integration.as_ref().map_or(0, |integration| {
        integration
            .views
            .iter()
            .filter(|view| view.kind == ResidentViewKind::Pixels)
            .count()
    });
    if pixels && pixel_views == 0 {
        return Err(manifest_error(
            "contributes=pixels@1 needs a view= line of the kind pixels",
        ));
    }
    let modified_time = match line {
        Some("writes=modified-time") => {
            line = lines.next();
            true
        }
        Some(line) if line.starts_with("writes=") => {
            return Err(manifest_error(
                "the only writes= line is writes=modified-time",
            ));
        }
        _ => false,
    };
    let asks = !origins.is_empty() || !programs.is_empty();
    let edits = match line {
        None => None,
        // The screens of a format view and the cells of a pixels view
        // propose their edits in a call of their own, not through a copy of
        // the input.
        Some("capability=edit") if input == Input::Document && !format_view && !pixels => {
            return Err(manifest_error(
                "capability=edit needs input=block or input=window, or contributes=format-view@2 or pixels@1",
            ));
        }
        Some("capability=resize") if format_view => {
            return Err(manifest_error(
                "a format view proposes same-length edits: use capability=edit",
            ));
        }
        Some("capability=resize") if pixels => {
            return Err(manifest_error(
                "a pixels view proposes same-length edits: use capability=edit",
            ));
        }
        Some("capability=edit" | "capability=resize") if output.is_some() && !format_view => {
            return Err(manifest_error(
                "a module either proposes an edit or derives output",
            ));
        }
        Some("capability=edit") => Some(EditCapability::Overwrite),
        Some("capability=resize") => Some(EditCapability::Resize),
        Some(line) if line.starts_with("capability=") => {
            return Err(manifest_error(
                "expected capability=edit or capability=resize",
            ));
        }
        Some(line) => return Err(misplaced_line(line)),
    };
    if let Some(line) = lines.next() {
        return Err(misplaced_line(line));
    }
    // A saved decision belongs to one module. With a service, another module
    // would decide what it applies to.
    if !uses.is_empty() && (edits.is_some() || asks) {
        return Err(manifest_error(
            "a module that uses a service cannot propose an edit, send requests or run programs",
        ));
    }
    // The header command only shows a file, at once and without a question.
    // A format view and a pixels view ask only when a key proposes bytes.
    let opening_edits = edits.is_some() && !format_view && !pixels;
    let opening_values = !arguments.is_empty() && !format_view;
    if (!formats.is_empty() || format_view) && (opening_edits || opening_values || asks) {
        return Err(manifest_error(
            "a module that opens a format cannot ask for values or do what the user decides about",
        ));
    }
    Ok(AnalysisManifest {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        identity: ArtifactIdentity::default(),
        input,
        formats,
        names,
        image,
        view,
        origins,
        programs,
        links,
        modified_time,
        actions,
        edits,
        storage,
        output,
        long,
        provides,
        uses,
        arguments,
        integration,
        help,
        contributions,
    })
}

/// A manifest line for an error message: printable and short.
fn quoted(line: &str) -> String {
    let mut text: String = line
        .chars()
        .take(60)
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect();
    if line.chars().nth(60).is_some() {
        text.push_str("...");
    }
    text
}

/// A positive decimal number without a sign or leading zeros.
fn small_number(text: &str) -> Option<u16> {
    (!text.is_empty() && !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// Read the `contributes=` lines and the lines of each declared point, in
/// this order: `contributes=`, `decoder=`, `cpu=`, `machine=`, `odd=`,
/// `bundle=`, `context=`, `unit=`, `elf-code=`, `address-space=`, `code=`, `label=`.
fn parse_contributions<'a>(
    line: &mut Option<&'a str>,
    lines: &mut std::str::Lines<'a>,
) -> Result<Contributions, Error> {
    let mut contributions = Contributions::default();
    while let Some(text) = line.and_then(|line| line.strip_prefix("contributes=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        let (point, version) = text.split_once('@').ok_or_else(|| {
            manifest_error(&format!(
                "{named}: expected contributes=<point>@<version>, such as contributes=decoder@1"
            ))
        })?;
        let version = small_number(version).ok_or_else(|| {
            manifest_error(&format!(
                "{named}: the version of a point is a number from 1"
            ))
        })?;
        let point = match point {
            "decoder" => ContributionPoint::Decoder,
            "address-map" => ContributionPoint::AddressMap,
            "format-view" => ContributionPoint::FormatView,
            "pixels" => ContributionPoint::Pixels,
            "assembler" => ContributionPoint::Assembler,
            _ => {
                return Err(manifest_error(&format!(
                    "{named}: unknown contribution point; this version of hiewbie implements decoder@1, decoder@2, assembler@1, address-map@2, format-view@2 and pixels@1"
                )));
            }
        };
        if !point.versions().contains(&version) {
            let known: Vec<String> = point
                .versions()
                .iter()
                .map(|version| format!("{}@{version}", point.name()))
                .collect();
            return Err(manifest_error(&format!(
                "{named}: this version of hiewbie implements {}",
                known.join(" and ")
            )));
        }
        if contributions.declares(point) {
            return Err(manifest_error(&format!(
                "{named}: a manifest declares each point once"
            )));
        }
        contributions.points.push(Contribution { point, version });
    }
    let decoder_version = contributions.version(ContributionPoint::Decoder);
    // The assembler serves the instruction sets of the `decoder=` lines.
    if contributions.declares(ContributionPoint::Assembler) && decoder_version.is_none() {
        return Err(manifest_error(
            "contributes=assembler@1 needs contributes=decoder@1 or contributes=decoder@2",
        ));
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("decoder=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        let Some(version) = decoder_version else {
            return Err(manifest_error(&format!(
                "{named}: a decoder= line needs contributes=decoder@1 or contributes=decoder@2 before it"
            )));
        };
        let decoder = parse_decoder(text, version)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
        if contributions
            .decoders
            .iter()
            .any(|other| other.id == decoder.id)
        {
            return Err(manifest_error(&format!(
                "{named}: two decoder= lines have the id {}",
                decoder.id
            )));
        }
        if contributions.decoders.len() == MAX_DECODERS {
            return Err(manifest_error(&format!(
                "{named}: a module declares at most {MAX_DECODERS} decoders"
            )));
        }
        contributions.decoders.push(decoder);
    }
    if let Some(version) = decoder_version
        && contributions.decoders.is_empty()
    {
        return Err(manifest_error(&format!(
            "contributes=decoder@{version} needs at least one decoder= line after it"
        )));
    }
    let most_profiles = if decoder_version == Some(1) {
        MAX_DECODER_PROFILES
    } else {
        MAX_DECODER_PROFILES_2
    };
    while let Some(text) = line.and_then(|line| line.strip_prefix("cpu=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        let mut fields = text.splitn(3, ':');
        let (Some(decoder), Some(id), Some(name)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err(manifest_error(&format!(
                "{named}: expected cpu=<decoder>:<profile>:<name>"
            )));
        };
        let Some(decoder) = contributions
            .decoders
            .iter_mut()
            .find(|declared| declared.id == decoder)
        else {
            return Err(manifest_error(&format!(
                "{named}: a cpu= line names the id of a decoder= line before it"
            )));
        };
        if !valid_local_id(id) {
            return Err(manifest_error(&format!(
                "{named}: a profile id has 1 to {MAX_LOCAL_ID_BYTES} lowercase letters, digits or hyphens"
            )));
        }
        if !valid_contribution_text(name, 40) {
            return Err(manifest_error(&format!(
                "{named}: a profile name has 1 to 40 printable ASCII characters"
            )));
        }
        if decoder.profiles.iter().any(|profile| profile.id == id) {
            return Err(manifest_error(&format!(
                "{named}: the decoder has a profile {id} already"
            )));
        }
        if decoder.profiles.len() == most_profiles {
            return Err(manifest_error(&format!(
                "{named}: a decoder has at most {most_profiles} profiles"
            )));
        }
        decoder.profiles.push(DecoderProfile {
            id: id.into(),
            name: name.into(),
        });
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("machine=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if decoder_version.is_none_or(|version| version < 2) {
            return Err(manifest_error(&format!(
                "{named}: a machine= line needs contributes=decoder@2 before it"
            )));
        }
        parse_machine(text, &mut contributions.decoders)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("odd=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if decoder_version.is_none_or(|version| version < 2) {
            return Err(manifest_error(&format!(
                "{named}: an odd= line needs contributes=decoder@2 before it"
            )));
        }
        parse_odd(text, &mut contributions.decoders)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("bundle=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if decoder_version.is_none_or(|version| version < 2) {
            return Err(manifest_error(&format!(
                "{named}: a bundle= line needs contributes=decoder@2 before it"
            )));
        }
        parse_bundle(text, &mut contributions.decoders)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("context=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if decoder_version.is_none_or(|version| version < 2) {
            return Err(manifest_error(&format!(
                "{named}: a context= line needs contributes=decoder@2 before it"
            )));
        }
        parse_context(text, &mut contributions.decoders)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("unit=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if decoder_version.is_none_or(|version| version < 2) {
            return Err(manifest_error(&format!(
                "{named}: a unit= line needs contributes=decoder@2 before it"
            )));
        }
        parse_unit(text, &mut contributions.decoders)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("elf-code=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if decoder_version != Some(2) {
            return Err(manifest_error(&format!(
                "{named}: an elf-code= line needs contributes=decoder@2 before it"
            )));
        }
        parse_elf_code(text, &mut contributions.decoders)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
    }
    while let Some(text) = line.and_then(|line| line.strip_prefix("address-space=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        if !contributions.declares(ContributionPoint::AddressMap) {
            return Err(manifest_error(&format!(
                "{named}: an address-space= line needs contributes=address-map before it"
            )));
        }
        if contributions.address_space.is_some() {
            return Err(manifest_error(&format!(
                "{named}: a module declares one address space"
            )));
        }
        let space = parse_address_space(text)
            .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?;
        contributions.address_space = Some(space);
    }
    if contributions.declares(ContributionPoint::AddressMap)
        && contributions.address_space.is_none()
    {
        return Err(manifest_error(
            "contributes=address-map needs an address-space= line after it",
        ));
    }
    if let Some(code) = line.and_then(|line| line.strip_prefix("code=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        let Some(space) = &mut contributions.address_space else {
            return Err(manifest_error(&format!(
                "{named}: a code= line needs an address-space= line before it"
            )));
        };
        space.code = Some(if let Some(built_in) = code.strip_prefix("hiewbie.") {
            CodeDeclaration::BuiltIn(
                MapCode::parse_built_in(built_in)
                    .map_err(|problem| manifest_error(&format!("{named}: {problem}")))?,
            )
        } else {
            let decoders = &contributions.decoders;
            let Some(decoder) = decoders.iter().find(|decoder| decoder.id == code) else {
                return Err(manifest_error(&format!(
                    "{named}: a code= line names the id of a decoder= line, or a decoder of the \
                     editor such as hiewbie.arm"
                )));
            };
            // A map counts in bytes and shows its addresses in them.
            if decoder.unit != 1 {
                return Err(manifest_error(&format!(
                    "{named}: a code= line names a decoder without a unit= line"
                )));
            }
            CodeDeclaration::Decoder(code.into())
        });
    }
    if let Some(label) = line.and_then(|line| line.strip_prefix("label=")) {
        let named = quoted(line.unwrap_or_default());
        *line = lines.next();
        let Some(space) = &mut contributions.address_space else {
            return Err(manifest_error(&format!(
                "{named}: a label= line needs an address-space= line before it"
            )));
        };
        if !(1..=MAX_FORMAT_LABEL).contains(&label.len())
            || !label.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(manifest_error(&format!(
                "{named}: a label= line has 1 to {MAX_FORMAT_LABEL} printable ASCII characters"
            )));
        }
        space.label = Some(label.into());
    }
    Ok(contributions)
}

/// Read `<id>:<name>:<address bits>`. The name may contain colons.
fn parse_address_space(text: &str) -> Result<AddressSpaceDeclaration, String> {
    const FORM: &str = "expected address-space=<id>:<name>:<address bits>";
    let (id, rest) = text.split_once(':').ok_or(FORM)?;
    let (name, bits) = rest.rsplit_once(':').ok_or(FORM)?;
    if !valid_local_id(id) {
        return Err(format!(
            "an address space id has 1 to {MAX_LOCAL_ID_BYTES} lowercase letters, digits or hyphens"
        ));
    }
    if !valid_contribution_text(name, 40) {
        return Err("an address space name has 1 to 40 printable ASCII characters".into());
    }
    let address_bits = small_number(bits)
        .filter(|bits| (u16::from(MIN_ADDRESS_BITS)..=u16::from(MAX_ADDRESS_BITS)).contains(bits))
        .and_then(|bits| u8::try_from(bits).ok())
        .ok_or_else(|| format!("an address has {MIN_ADDRESS_BITS} to {MAX_ADDRESS_BITS} bits"))?;
    Ok(AddressSpaceDeclaration {
        id: id.into(),
        name: name.into(),
        address_bits,
        code: None,
        label: None,
    })
}

/// Read `<decoder>:<format>:<value>[:<profile>]` and add it to its decoder.
fn parse_machine(text: &str, decoders: &mut [DecoderDeclaration]) -> Result<(), String> {
    const FORM: &str = "expected machine=<decoder>:<elf, pe or macho>:<value>[:<profile>]";
    let fields: Vec<&str> = text.split(':').collect();
    let (id, format, value, profile) = match fields[..] {
        [id, format, value] => (id, format, value, None),
        [id, format, value, profile] => (id, format, value, Some(profile)),
        _ => return Err(FORM.into()),
    };
    let format: MachineFormat = format.parse().map_err(|()| FORM)?;
    let highest = format.highest();
    let machine = (!value.starts_with('0') && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse::<u32>().ok())
        .flatten()
        .filter(|machine| *machine <= highest)
        .ok_or_else(|| {
            format!(
                "a machine value of {} is a decimal number from 1 to {highest}",
                format.name()
            )
        })?;
    let bindings = || decoders.iter().flat_map(|decoder| &decoder.machines);
    if bindings().any(|other| other.format == format && other.machine == machine) {
        return Err("two machine= lines have the same format and value".into());
    }
    if bindings().count() == MAX_MACHINE_BINDINGS {
        return Err(format!(
            "a module has at most {MAX_MACHINE_BINDINGS} machine= lines"
        ));
    }
    let decoder = decoders
        .iter_mut()
        .find(|decoder| decoder.id == id)
        .ok_or("a machine= line names the id of a decoder= line before it")?;
    let profile = profile
        .map(|id| {
            decoder
                .profiles
                .iter()
                .position(|profile| profile.id == id)
                .ok_or("a machine= line names a profile of its decoder")
        })
        .transpose()?;
    decoder.machines.push(MachineBinding {
        format,
        machine,
        profile,
    });
    Ok(())
}

/// Read `<decoder>:<decoder of odd code addresses>` and add it to the first.
fn parse_odd(text: &str, decoders: &mut [DecoderDeclaration]) -> Result<(), &'static str> {
    let (even, odd) = text
        .split_once(':')
        .ok_or("expected odd=<decoder>:<decoder of odd code addresses>")?;
    if even == odd
        || [even, odd]
            .iter()
            .any(|id| !decoders.iter().any(|d| d.id == *id))
    {
        return Err("an odd= line names the ids of two decoder= lines before it");
    }
    // Each decoder has one state, so a code address has one meaning.
    if decoders
        .iter()
        .any(|decoder| decoder.odd.iter().any(|id| id == odd || id == even))
        || decoders
            .iter()
            .any(|decoder| decoder.id == odd && !decoder.odd.is_empty())
    {
        return Err("a decoder of odd code addresses is in one odd= line");
    }
    if let Some(decoder) = decoders.iter_mut().find(|decoder| decoder.id == even) {
        decoder.odd.push(odd.into());
    }
    Ok(())
}

/// Read `<id>:<name>:<longest>:<alignment>:<address bits>`. The name may
/// contain colons; the numbers are decimal.
fn parse_decoder(text: &str, version: u16) -> Result<DecoderDeclaration, String> {
    const FORM: &str = "expected decoder=<id>:<name>:<longest>:<alignment>:<address bits>";
    let (id, rest) = text.split_once(':').ok_or(FORM)?;
    let mut tail = rest.rsplitn(4, ':');
    let (Some(bits), Some(alignment), Some(longest), Some(name)) =
        (tail.next(), tail.next(), tail.next(), tail.next())
    else {
        return Err(FORM.into());
    };
    if !valid_local_id(id) {
        return Err(format!(
            "a decoder id has 1 to {MAX_LOCAL_ID_BYTES} lowercase letters, digits or hyphens"
        ));
    }
    if !valid_contribution_text(name, 40) {
        return Err("a decoder name has 1 to 40 printable ASCII characters".into());
    }
    let most = if version == 1 {
        MAX_INSTRUCTION_BYTES
    } else {
        MAX_CONTRIBUTED_INSTRUCTION_BYTES
    };
    let longest = small_number(longest)
        .filter(|longest| usize::from(*longest) <= most)
        .ok_or_else(|| format!("the longest instruction is 1 to {most} bytes"))?;
    let alignment = small_number(alignment)
        .filter(|alignment| *alignment <= longest)
        .ok_or("the alignment is 1 to the longest instruction")?;
    let address_bits = small_number(bits)
        .filter(|bits| (u16::from(MIN_ADDRESS_BITS)..=u16::from(MAX_ADDRESS_BITS)).contains(bits))
        .ok_or_else(|| format!("an address has {MIN_ADDRESS_BITS} to {MAX_ADDRESS_BITS} bits"))?;
    // Each value was checked against a bound below 256.
    let byte = |value: u16| u8::try_from(value).unwrap_or(u8::MAX);
    Ok(DecoderDeclaration {
        id: id.into(),
        name: name.into(),
        longest: byte(longest),
        alignment: byte(alignment),
        address_bits: byte(address_bits),
        profiles: Vec::new(),
        machines: Vec::new(),
        elf_code: None,
        odd: Vec::new(),
        bundle: None,
        context: None,
        config: None,
        unit: 1,
        pointer_unit: 1,
    })
}

/// Restrict an explicit decoder to an exact ELF variant. The identifier
/// covers EI_CLASS through EI_ABIVERSION. The marker is one whole section.
fn parse_elf_code(text: &str, decoders: &mut [DecoderDeclaration]) -> Result<(), &'static str> {
    const FORM: &str =
        "expected elf-code=<decoder>:<machine>:<ident>:<flags>:<section>:<type>:<bytes>";
    let mut fields = text.split(':');
    let id = fields.next().ok_or(FORM)?;
    let machine = fields.next().and_then(small_number).ok_or(FORM)?;
    let hex = |s: &str| {
        if s.is_empty()
            || s.len() > 128
            || !s.len().is_multiple_of(2)
            || !s.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
            .collect::<Option<Vec<_>>>()
    };
    let number = |s: &str| Some(u32::from_be_bytes(hex(s)?.try_into().ok()?));
    let ident: [u8; 5] = fields
        .next()
        .and_then(hex)
        .and_then(|b| b.try_into().ok())
        .ok_or(FORM)?;
    let flags = fields.next().and_then(number).ok_or(FORM)?;
    let section = fields.next().ok_or(FORM)?;
    let kind = fields.next().and_then(number).ok_or(FORM)?;
    let bytes = fields.next().and_then(hex).ok_or(FORM)?;
    if fields.next().is_some()
        || !matches!(ident, [1 | 2, 1 | 2, 1, _, _])
        || matches!(kind, 0 | 8)
        || !(1..=64).contains(&section.len())
        || !section.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(FORM);
    }
    if decoders.iter().any(|d| d.odd.iter().any(|odd| odd == id)) {
        return Err("an elf-code= decoder cannot be the target of an odd= line");
    }
    let decoder = decoders
        .iter_mut()
        .find(|d| d.id == id)
        .ok_or("an elf-code= line names the id of a decoder= line before it")?;
    if decoder.elf_code.is_some() || !decoder.machines.is_empty() || !decoder.odd.is_empty() {
        return Err(
            "an explicit decoder has at most one elf-code= line and no machine= or odd= line",
        );
    }
    decoder.elf_code = Some(std::sync::Arc::new(ElfCode {
        machine,
        ident,
        flags,
        section: section.into(),
        kind,
        bytes,
    }));
    Ok(())
}

/// Read `<decoder>:<bytes>` and give the decoder that many bytes in front of
/// its window.
fn parse_context(text: &str, decoders: &mut [DecoderDeclaration]) -> Result<(), String> {
    let (id, bytes) = text
        .split_once(':')
        .ok_or("expected context=<decoder>:<bytes>")?;
    let decoder = decoders
        .iter_mut()
        .find(|decoder| decoder.id == id)
        .ok_or("a context= line names the id of a decoder= line before it")?;
    if decoder.context.is_some() {
        return Err("a decoder has one context= line".into());
    }
    let bytes = small_number(bytes)
        .filter(|bytes| (u16::from(decoder.longest)..=MAX_CONTEXT_BYTES).contains(bytes))
        .ok_or_else(|| {
            format!("the context is from the longest instruction to {MAX_CONTEXT_BYTES} bytes")
        })?;
    decoder.context = Some(bytes);
    Ok(())
}

/// Read `<decoder>:<argument>` and give the decoder the file of the argument.
fn parse_config(
    text: &str,
    decoders: &mut [DecoderDeclaration],
    arguments: &[Argument],
) -> Result<(), &'static str> {
    let (id, argument) = text
        .split_once(':')
        .ok_or("expected config=<decoder>:<argument>")?;
    let argument = arguments
        .iter()
        .position(|known| known.id == argument && known.kind == ArgumentKind::File)
        .ok_or("a config= line names an argument= line of the kind file before it")?;
    if arguments[argument].optional {
        return Err("the file of a config= line is not optional");
    }
    if decoders
        .iter()
        .any(|decoder| decoder.odd.iter().any(|odd| odd == id))
    {
        return Err("a decoder of odd code addresses takes no config= line");
    }
    let decoder = decoders
        .iter_mut()
        .find(|decoder| decoder.id == id)
        .ok_or("a config= line names the id of a decoder= line before it")?;
    if decoder.config.is_some() {
        return Err("a decoder has one config= line");
    }
    if decoder.unit != 1 {
        return Err("a decoder with a config= line has no unit= line");
    }
    // The file of the user says what these lines would say.
    if decoder.elf_code.is_some() {
        return Err("a decoder with a config= line has no elf-code= line");
    }
    if !decoder.profiles.is_empty()
        || !decoder.machines.is_empty()
        || !decoder.odd.is_empty()
        || decoder.bundle.is_some()
        || decoder.context.is_some()
    {
        return Err(
            "a decoder with a config= line has no cpu=, machine=, odd=, bundle= or context= line",
        );
    }
    decoder.config = Some(argument);
    Ok(())
}

/// Read `<decoder>:<bytes>` and give the decoder addresses of that many bytes.
/// With `:1` behind it, the pointers that a program stores count bytes.
fn parse_unit(text: &str, decoders: &mut [DecoderDeclaration]) -> Result<(), &'static str> {
    let (id, bytes) = text
        .split_once(':')
        .ok_or("expected unit=<decoder>:<bytes>")?;
    let (bytes, pointers) = match bytes.split_once(':') {
        Some((bytes, "1")) => (bytes, true),
        Some(_) => return Err("the pointers of a unit= line count units, or bytes with :1"),
        None => (bytes, false),
    };
    let decoder = decoders
        .iter_mut()
        .find(|decoder| decoder.id == id)
        .ok_or("a unit= line names the id of a decoder= line before it")?;
    if decoder.unit != 1 {
        return Err("a decoder has one unit= line");
    }
    if decoder.bundle.is_some() {
        return Err("a decoder with a bundle= line has no unit= line");
    }
    // The views rewrite the address operands of wider decoders, as bytes.
    if decoder.address_bits >= 32 {
        return Err("a decoder with a unit= line has addresses of less than 32 bits");
    }
    let unit = small_number(bytes)
        .and_then(|bytes| u8::try_from(bytes).ok())
        .filter(|bytes| [2, 4, 8].contains(bytes) && decoder.alignment.is_multiple_of(*bytes))
        .ok_or("an address unit has 2, 4 or 8 bytes, which divide the alignment")?;
    decoder.unit = unit;
    decoder.pointer_unit = if pointers { 1 } else { unit };
    Ok(())
}

/// Read `<decoder>:<bytes>:<first bit>+<bits>,...` and add the layout to the
/// decoder.
fn parse_bundle(text: &str, decoders: &mut [DecoderDeclaration]) -> Result<(), String> {
    const FORM: &str = "expected bundle=<decoder>:<bytes>:<first bit>+<bits>,...";
    let mut fields = text.split(':');
    let (Some(id), Some(bytes), Some(slots), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(FORM.into());
    };
    let decoder = decoders
        .iter_mut()
        .find(|decoder| decoder.id == id)
        .ok_or("a bundle= line names the id of a decoder= line before it")?;
    if decoder.bundle.is_some() {
        return Err("a decoder has one bundle= line".into());
    }
    let bytes = small_number(bytes)
        .and_then(|bytes| u8::try_from(bytes).ok())
        .filter(|bytes| bytes.is_power_of_two() && *bytes == decoder.longest)
        .ok_or("a bundle has 2, 4, 8, 16 or 32 bytes, as many as the longest instruction")?;
    let mut layout = BundleLayout {
        bytes,
        slots: Vec::new(),
    };
    for slot in slots.split(',') {
        let (first, count) = slot.split_once('+').ok_or(FORM)?;
        let first = if first == "0" {
            Some(0)
        } else {
            small_number(first)
        };
        let (Some(first), Some(count)) = (first, small_number(count)) else {
            return Err(FORM.into());
        };
        let slot = SlotBits { first, count };
        let fits = match layout.slots.last() {
            None => slot.byte() == 0,
            Some(before) => first >= before.end() && slot.byte() > before.byte(),
        };
        if !fits
            || first
                .checked_add(count)
                .is_none_or(|end| end > 8 * u16::from(bytes))
        {
            return Err(
                "the slots of a bundle are in order, do not overlap, and each starts in \
                 another byte, the first one in byte 0"
                    .into(),
            );
        }
        layout.slots.push(slot);
    }
    if !(2..=MAX_BUNDLE_SLOTS).contains(&layout.slots.len()) {
        return Err(format!("a bundle has 2 to {MAX_BUNDLE_SLOTS} slots"));
    }
    decoder.bundle = Some(layout);
    Ok(())
}

/// What a module wants to change, before the host checks it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Edited {
    /// The whole input, as long as before, with other bytes in it.
    Input(Vec<u8>),
    /// Ranges and the bytes to put there, relative to the start of the input,
    /// in order and apart.
    Ranges(Vec<LiteralReplacement>),
    /// Bytes to put over the document at these offsets, as many as they
    /// replace, in order and apart: what a field of a format view proposes.
    Fields(Vec<(FileOffset, Vec<u8>)>),
}

/// A change an extension proposes, bound to the document revision it read.
#[derive(Clone, Debug)]
pub struct ProposedEdit {
    revision: DocumentRevision,
    change: Change,
}

#[derive(Clone, Debug)]
enum Change {
    Overwrite {
        base: FileOffset,
        original: Vec<u8>,
        edited: Vec<u8>,
        /// Index of the first changed byte and one past the last.
        span: (usize, usize),
    },
    Replace {
        /// Never empty; document offsets.
        ranges: Vec<LiteralReplacement>,
        /// The start of what the first range replaces, for the review.
        before: Vec<u8>,
    },
}

/// Enough of a replaced range to review it.
const REVIEW_BYTES: u64 = 64;

impl ProposedEdit {
    /// `None` when no byte changes. `original` is the input the module read,
    /// which starts at `base`; a module that reads the document itself has
    /// none.
    pub fn new<S: ByteSource>(
        document: &mut Document<S>,
        base: FileOffset,
        revision: DocumentRevision,
        original: Vec<u8>,
        edited: Edited,
    ) -> Result<Option<Self>, Error> {
        let change = match edited {
            Edited::Input(edited) => Self::overwriting(base, original, edited)?,
            Edited::Ranges(ranges) => {
                if !revision.matches(document) {
                    return Err(changed_document());
                }
                Self::replacing(document, base, ranges)?
            }
            Edited::Fields(patches) => {
                if !revision.matches(document) {
                    return Err(changed_document());
                }
                Self::patching(document, &patches)?
            }
        };
        Ok(change.map(|change| Self { revision, change }))
    }

    fn overwriting(
        base: FileOffset,
        original: Vec<u8>,
        edited: Vec<u8>,
    ) -> Result<Option<Change>, Error> {
        if original.len() != edited.len() {
            return Err(Error::Analysis(
                "The proposed bytes do not cover the analyzed range".into(),
            ));
        }
        let changed = |index: &usize| original[*index] != edited[*index];
        let Some(first) = (0..original.len()).find(changed) else {
            return Ok(None);
        };
        let last = (0..original.len()).rfind(changed).unwrap_or(first);
        Ok(Some(Change::Overwrite {
            base,
            original,
            edited,
            span: (first, last + 1),
        }))
    }

    /// The smallest overwrite that covers same-length patches, with the
    /// document's own bytes between them.
    fn patching<S: ByteSource>(
        document: &mut Document<S>,
        patches: &[(FileOffset, Vec<u8>)],
    ) -> Result<Option<Change>, Error> {
        let invalid = |reason: &str| Err(Error::Analysis(format!("The proposal {reason}")));
        let (Some((first, _)), Some((last, last_bytes))) = (patches.first(), patches.last()) else {
            return Ok(None);
        };
        let mut end = first.get();
        for (offset, bytes) in patches {
            if bytes.is_empty() || offset.get() < end {
                return invalid("has an empty range or ranges out of order");
            }
            end = offset.get().saturating_add(bytes.len() as u64);
        }
        let span = last
            .get()
            .checked_add(last_bytes.len() as u64)
            .map(|end| end - first.get())
            .filter(|span| *span <= MAX_EDIT_BYTES as u64)
            .and_then(|span| usize::try_from(span).ok());
        let Some(span) = span else {
            return invalid("spans more than 64 KiB");
        };
        let original = read_exact(document, *first, span)?;
        let mut edited = original.clone();
        for (offset, bytes) in patches {
            let at = (offset.get() - first.get()) as usize;
            edited[at..at + bytes.len()].copy_from_slice(bytes);
        }
        Self::overwriting(*first, original, edited)
    }

    fn replacing<S: ByteSource>(
        document: &mut Document<S>,
        base: FileOffset,
        proposed: Vec<LiteralReplacement>,
    ) -> Result<Option<Change>, Error> {
        let mut ranges = Vec::with_capacity(proposed.len());
        for mut range in proposed {
            range.offset = base
                .get()
                .checked_add(range.offset.get())
                .map(FileOffset::new)
                .ok_or_else(|| Error::Analysis("A proposed range is outside the file".into()))?;
            // Leave out ranges that get the bytes they have.
            if range.removed != range.bytes.len() as u64
                || read_exact(document, range.offset, range.bytes.len())? != range.bytes
            {
                ranges.push(range);
            }
        }
        let Some(first) = ranges.first() else {
            return Ok(None);
        };
        let shown = first.removed.min(REVIEW_BYTES) as usize;
        let before = read_exact(document, first.offset, shown)?;
        Ok(Some(Change::Replace { ranges, before }))
    }

    /// Existing bytes that the edit overwrites or removes.
    pub fn changed_bytes(&self) -> u64 {
        match &self.change {
            Change::Overwrite { .. } => self
                .pairs()
                .filter(|(before, after)| before != after)
                .count() as u64,
            Change::Replace { ranges, .. } => ranges.iter().map(|range| range.removed).sum(),
        }
    }

    /// How much longer the edit makes the document; negative for shorter.
    pub fn length_change(&self) -> i64 {
        match &self.change {
            Change::Overwrite { .. } => 0,
            Change::Replace { ranges, .. } => ranges
                .iter()
                .map(|range| range.bytes.len() as i64 - range.removed as i64)
                .sum(),
        }
    }

    /// Runs of consecutive changed bytes, or the replaced ranges.
    pub fn ranges(&self) -> usize {
        if let Change::Replace { ranges, .. } = &self.change {
            return ranges.len();
        }
        let mut ranges = 0;
        let mut inside = false;
        for (before, after) in self.pairs() {
            let changed = before != after;
            ranges += usize::from(changed && !inside);
            inside = changed;
        }
        ranges
    }

    /// The smallest range with every change. It is empty for an insertion at
    /// one place.
    pub fn range(&self) -> FileRange {
        let (start, end) = match &self.change {
            Change::Overwrite { base, span, .. } => {
                (base.get() + span.0 as u64, base.get() + span.1 as u64)
            }
            Change::Replace { ranges, .. } => {
                let last = &ranges[ranges.len() - 1];
                (ranges[0].offset.get(), last.offset.get() + last.removed)
            }
        };
        FileRange {
            offset: FileOffset::new(start),
            len: end - start,
        }
    }

    /// The first changed run, before and after, up to `limit` bytes.
    pub fn first_run(&self, limit: usize) -> (&[u8], &[u8]) {
        match &self.change {
            Change::Overwrite {
                original,
                edited,
                span: (first, end),
                ..
            } => {
                let run = (*first..*end)
                    .take_while(|index| original[*index] != edited[*index])
                    .take(limit)
                    .count();
                (
                    &original[*first..*first + run],
                    &edited[*first..*first + run],
                )
            }
            Change::Replace { ranges, before } => {
                let after = &ranges[0].bytes;
                (
                    &before[..limit.min(before.len())],
                    &after[..limit.min(after.len())],
                )
            }
        }
    }

    /// The changed bytes of an overwrite, for example
    /// `00004010: 00 -> 80   00004018: 7E -> 6E`, as many runs as fit into
    /// `columns`, and how many more bytes change.
    pub fn changed_runs(&self, columns: usize) -> String {
        let start = self.range().offset.get();
        let mut runs: Vec<(u64, String, String)> = Vec::new();
        let mut last = None;
        for (index, (before, after)) in self.pairs().enumerate() {
            if before == after {
                continue;
            }
            if last.is_none_or(|last| last + 1 != index) {
                runs.push((start + index as u64, String::new(), String::new()));
            }
            last = Some(index);
            if let Some((_, old, new)) = runs.last_mut() {
                old.push_str(&format!("{before:02X}"));
                new.push_str(&format!("{after:02X}"));
            }
        }
        let more = |bytes: usize| format!("   {bytes} more");
        let mut left: usize = runs.iter().map(|(_, old, _)| old.len() / 2).sum();
        let mut line = String::new();
        for (offset, old, new) in runs {
            let run = format!("{offset:08X}: {old} -> {new}");
            let gap = if line.is_empty() { "" } else { "   " };
            let after = left - old.len() / 2;
            let rest = if after == 0 { 0 } else { more(after).len() };
            if line.len() + gap.len() + run.len() + rest > columns {
                break;
            }
            line.push_str(gap);
            line.push_str(&run);
            left = after;
        }
        match (line.is_empty(), left) {
            (true, _) => self.start_of_first_run(columns),
            (false, 0) => line,
            (false, left) => line + &more(left),
        }
    }

    /// The start of a run that is longer than `columns`, for example
    /// `00000008: 001122... -> AABBCC...   37 more`.
    fn start_of_first_run(&self, columns: usize) -> String {
        let changed = self.pairs().filter(|(before, after)| before != after);
        let changed = changed.count();
        if changed == 0 {
            return self.summary();
        }
        let skipped = self.pairs().take_while(|(before, after)| before == after);
        let skipped = skipped.count();
        let offset = self.range().offset.get() + skipped as u64;
        let shown = |bytes: usize| {
            let mut texts = (String::new(), String::new());
            for (before, after) in self.pairs().skip(skipped).take(bytes) {
                texts.0.push_str(&format!("{before:02X}"));
                texts.1.push_str(&format!("{after:02X}"));
            }
            let (old, new) = texts;
            let more = changed.saturating_sub(bytes);
            format!("{offset:08X}: {old}... -> {new}...   {more} more")
        };
        (1..=columns / 4)
            .rev()
            .map(shown)
            .find(|line| line.len() <= columns)
            .unwrap_or_else(|| self.summary())
    }

    /// For example `12 bytes in 2 ranges, 00000010-0000003F`, or with another
    /// number of bytes `-8 +4 bytes in 1 range, 00000010-00000017`.
    pub fn summary(&self) -> String {
        let FileRange { offset, len } = self.range();
        let first = offset.get();
        let ranges = self.ranges();
        format!(
            "{} in {ranges} range{}, {first:08X}{}",
            self.amount(),
            plural(ranges as u64),
            match len.checked_sub(1) {
                Some(rest) => format!("-{:08X}", first + rest),
                None => String::new(),
            }
        )
    }

    /// The status after staging, for example `Staged 12 changed bytes`.
    pub fn staged(&self) -> String {
        match &self.change {
            Change::Overwrite { .. } => {
                let changed = self.changed_bytes();
                format!("Staged {changed} changed byte{}", plural(changed))
            }
            Change::Replace { .. } => format!("Staged {}", self.amount()),
        }
    }

    fn amount(&self) -> String {
        let changed = self.changed_bytes();
        match &self.change {
            Change::Overwrite { .. } => format!("{changed} byte{}", plural(changed)),
            Change::Replace { ranges, .. } => {
                let added: usize = ranges.iter().map(|range| range.bytes.len()).sum();
                format!("-{changed} +{added} bytes")
            }
        }
    }

    /// What the edit does to the bytes after it, when it moves them.
    pub fn movement(&self) -> Option<String> {
        if !self.moves_bytes() {
            return None;
        }
        let change = self.length_change();
        let bytes = change.unsigned_abs();
        Some(match change {
            0 => "The file keeps its length, but bytes move in it".into(),
            _ => format!(
                "The file gets {bytes} byte{} {}; what follows moves",
                plural(bytes),
                if change < 0 { "shorter" } else { "longer" }
            ),
        })
    }

    pub(crate) fn moves_bytes(&self) -> bool {
        matches!(&self.change, Change::Replace { ranges, .. }
            if ranges.iter().any(|range| range.removed != range.bytes.len() as u64))
    }

    /// The first changed run as hex bytes, before and after, for example
    /// `00000010: CC CC CC CC → 90 90 90 90`. Longer runs end in `…`.
    pub fn preview(&self, limit: usize) -> String {
        let (before, after) = self.first_run(limit.saturating_add(1));
        let hex = |bytes: &[u8]| {
            if bytes.is_empty() {
                return "nothing".into();
            }
            let mut text = bytes
                .iter()
                .take(limit)
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            if bytes.len() > limit {
                text.push_str(" …");
            }
            text
        };
        format!(
            "{:08X}: {} → {}",
            self.range().offset.get(),
            hex(before),
            hex(after)
        )
    }

    /// Stage the edit as one undoable command if the document is still the
    /// one the module read.
    pub(crate) fn stage<S: ByteSource>(&self, document: &mut Document<S>) -> Result<(), Error> {
        if !self.revision.matches(document) {
            return Err(changed_document());
        }
        match &self.change {
            Change::Overwrite {
                base,
                original,
                edited,
                span: (first, end),
            } => {
                if read_exact(document, *base, original.len())? != *original {
                    return Err(changed_document());
                }
                let offset = FileOffset::new(base.get() + *first as u64);
                document.overwrite(offset, &edited[*first..*end])
            }
            Change::Replace { ranges, .. } => document.replace_many_literal(ranges).map(|_| ()),
        }
    }

    fn pairs(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        let (before, after) = match &self.change {
            Change::Overwrite {
                original,
                edited,
                span: (first, end),
                ..
            } => (&original[*first..*end], &edited[*first..*end]),
            Change::Replace { .. } => (&[][..], &[][..]),
        };
        before.iter().copied().zip(after.iter().copied())
    }
}

fn plural(count: u64) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn changed_document() -> Error {
    Error::Analysis("The document changed after the extension ran; run it again".into())
}

fn read_exact<S: ByteSource>(
    document: &mut Document<S>,
    offset: FileOffset,
    len: usize,
) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; len];
    if document.read_at(offset, &mut bytes)? == len {
        Ok(bytes)
    } else {
        Err(Error::Analysis(
            "A proposed range is outside the file".into(),
        ))
    }
}

/// Parse data-only schema 4 declarations. Only printable ASCII labels are accepted.
fn parse_data(input: &str, keys: bool) -> Result<Descriptor, Error> {
    let mut lines = input.lines();
    let invalid = manifest_error;
    lines.next();
    lines.next();
    let id = lines
        .next()
        .and_then(|line| line.strip_prefix("id="))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .ok_or_else(|| invalid("expected a lowercase ASCII id of 1 to 32 characters"))?;
    let name = lines
        .next()
        .and_then(|line| line.strip_prefix("name="))
        .filter(|name| {
            !name.trim().is_empty()
                && name.len() <= 40
                && name.bytes().all(|b| (b' '..=b'~').contains(&b))
        })
        .ok_or_else(|| invalid("expected a printable ASCII name of 1 to 40 characters"))?;
    if keys {
        return KeyMap::parse(id, name, lines).map(Descriptor::Keys);
    }
    let operation = match lines.next() {
        Some("operation=first-block-byte") => Operation::FirstBlockByte,
        Some("operation=invert-block") => Operation::InvertBlock,
        _ => return Err(invalid("unknown or missing operation")),
    };
    if lines.next().is_some() {
        return Err(invalid("unexpected extra line"));
    }
    Ok(Descriptor::Operation(Manifest {
        id: id.into(),
        name: name.into(),
        operation,
    }))
}

/// Entries may only be registered by explicit frontend actions.
#[derive(Clone, Default)]
pub struct Catalog {
    local: Vec<Descriptor>,
    /// The ID of the key map that is on.
    keys: Option<String>,
}

/// One catalog row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Entry<'a> {
    Operation { name: &'a str, operation: Operation },
    Keys { map: &'a KeyMap, on: bool },
    Analysis(&'a AnalysisManifest),
}

impl Entry<'_> {
    pub fn name(&self) -> &str {
        match self {
            Self::Operation { name, .. } => name,
            Self::Keys { map, .. } => &map.name,
            Self::Analysis(manifest) => &manifest.name,
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Operation { operation, .. } => operation.description(),
            Self::Keys { on: false, .. } => "Type other characters in Text and Hex edit",
            Self::Keys { on: true, .. } => "On: typed text uses this key map",
            Self::Analysis(manifest) => manifest.input.description(),
        }
    }
}

pub const BUNDLED: &[(&str, &str, Operation)] = &[
    (
        "first-block-byte",
        "First block byte",
        Operation::FirstBlockByte,
    ),
    ("invert-block", "Invert block bits", Operation::InvertBlock),
];

/// A command together with the plugin generation that owns it.
#[derive(Clone, Copy, Debug)]
pub struct RegisteredExtensionCommand<'a> {
    pub manifest: &'a AnalysisManifest,
    pub command: &'a ExtensionCommand,
}

impl RegisteredExtensionCommand<'_> {
    #[must_use]
    pub fn id(&self) -> String {
        self.command.full_id(&self.manifest.id)
    }
}

impl Catalog {
    pub fn len(&self) -> usize {
        BUNDLED.len() + self.local.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Commands contributed by loaded plugin artifacts, in catalog and
    /// manifest order. Data-only entries and plugins without commands contribute none.
    pub fn commands(&self) -> impl Iterator<Item = RegisteredExtensionCommand<'_>> {
        self.local
            .iter()
            .filter_map(|descriptor| match descriptor {
                Descriptor::Analysis(manifest) => Some(manifest.as_ref()),
                Descriptor::Operation(_) | Descriptor::Keys(_) => None,
            })
            .flat_map(|manifest| {
                manifest
                    .integration
                    .as_ref()
                    .map_or([].as_slice(), |integration| integration.commands.as_slice())
                    .iter()
                    .map(move |command| RegisteredExtensionCommand { manifest, command })
            })
    }

    /// Resolve a full contributed command ID through the same registry used
    /// for presentation. The frontend still rechecks its applicability.
    pub fn command(&self, id: &str) -> Option<RegisteredExtensionCommand<'_>> {
        self.commands().find(|registered| registered.id() == id)
    }

    /// Whether every service this manifest uses has an exact loaded provider.
    #[must_use]
    pub fn dependencies_ready(&self, manifest: &AnalysisManifest) -> bool {
        self.missing_dependency(manifest).is_none()
    }

    /// The first exact service contract this manifest still needs.
    #[must_use]
    pub fn missing_dependency<'a>(&self, manifest: &'a AnalysisManifest) -> Option<&'a Service> {
        manifest.uses.iter().find(|required| {
            !self.local.iter().any(|descriptor| {
                matches!(descriptor, Descriptor::Analysis(provider)
                    if provider.provides.as_ref() == Some(*required))
            })
        })
    }

    /// Suggested chords claimed by more than one loaded plugin command. They
    /// remain unbound until the user resolves the conflict.
    pub fn shortcut_conflicts(&self) -> Vec<String> {
        let mut seen = Vec::<&str>::new();
        let mut conflicts = Vec::<String>::new();
        for shortcut in self
            .commands()
            .filter_map(|registered| registered.command.shortcut.as_deref())
        {
            if seen.contains(&shortcut) {
                if !conflicts.iter().any(|known| known == shortcut) {
                    conflicts.push(shortcut.into());
                }
            } else {
                seen.push(shortcut);
            }
        }
        conflicts
    }

    pub fn entry(&self, index: usize) -> Option<Entry<'_>> {
        if let Some((_, name, operation)) = BUNDLED.get(index) {
            return Some(Entry::Operation {
                name,
                operation: *operation,
            });
        }
        self.local
            .get(index.checked_sub(BUNDLED.len())?)
            .map(|entry| match entry {
                Descriptor::Operation(manifest) => Entry::Operation {
                    name: &manifest.name,
                    operation: manifest.operation,
                },
                Descriptor::Keys(map) => Entry::Keys {
                    map,
                    on: self.keys.as_ref() == Some(&map.id),
                },
                Descriptor::Analysis(manifest) => Entry::Analysis(manifest),
            })
    }

    /// Turn the key map in a row on, in place of another one, or off. Returns
    /// what to say, or nothing if the row is no key map.
    pub fn toggle_keys(&mut self, index: usize) -> Option<String> {
        let Some(Entry::Keys { map, on }) = self.entry(index) else {
            return None;
        };
        let (id, name) = (map.id.clone(), &map.name);
        let message = if on {
            format!("{name}: off")
        } else {
            format!("{name}: on for typed text until you turn it off in the same way")
        };
        self.keys = (!on).then_some(id);
        Some(message)
    }

    /// The character that a key types into Text or into the characters of Hex.
    pub fn typed(&self, key: char) -> char {
        let Some(id) = &self.keys else {
            return key;
        };
        self.local
            .iter()
            .find_map(|entry| match entry {
                Descriptor::Keys(map) if map.id == *id => Some(map.typed(key)),
                _ => None,
            })
            .unwrap_or(key)
    }

    /// The first module whose manifest has a signature that matches. A
    /// module with a format view is not one: F8 opens its pages by the rules
    /// of [`crate::format_view::ViewChoice`]. Nor is a module with pixel
    /// views, whose signatures choose its views.
    pub fn format_reader<S: ByteSource>(&self, document: &mut Document<S>) -> Option<usize> {
        self.local
            .iter()
            .position(|entry| match entry {
                Descriptor::Analysis(manifest) => {
                    manifest.format_view().is_none()
                        && !manifest.contributions.declares(ContributionPoint::Pixels)
                        && manifest
                            .formats
                            .iter()
                            .any(|signature| signature.matches(document))
                }
                Descriptor::Operation(_) | Descriptor::Keys(_) => false,
            })
            .map(|index| BUNDLED.len() + index)
    }

    /// Register source declarations for a data-only extension.
    pub fn register(&mut self, input: &str) -> Result<usize, Error> {
        self.register_descriptor(Descriptor::parse(input)?)
    }

    /// Register a parsed data-only artifact. Executable plugins must be loaded
    /// before entering through [`Self::register_analysis`].
    pub fn register_descriptor(&mut self, descriptor: Descriptor) -> Result<usize, Error> {
        match descriptor {
            Descriptor::Analysis(_) => Err(Error::Analysis(
                "Plugin artifacts must be validated and loaded first".into(),
            )),
            descriptor => self.add(descriptor),
        }
    }

    /// Register an analysis manifest whose module the frontend has verified
    /// and loaded.
    pub fn register_analysis(&mut self, manifest: Box<AnalysisManifest>) -> Result<usize, Error> {
        self.add(Descriptor::Analysis(manifest))
    }

    /// The row with this manifest id.
    pub fn position(&self, id: &str) -> Option<usize> {
        (0..self.len()).find(|&index| self.id(index) == Some(id))
    }

    /// The manifest id of a row.
    pub fn id(&self, index: usize) -> Option<&str> {
        match BUNDLED.get(index) {
            Some((id, _, _)) => Some(id),
            None => self
                .local
                .get(index.checked_sub(BUNDLED.len())?)
                .map(Descriptor::id),
        }
    }

    /// Reorder the local rows by their ids. Equal rows keep their order. The
    /// first extension that claims a file or a key wins, so an order that
    /// depends on when each one was loaded would change what the editor does.
    pub fn sort_local_by(&mut self, mut compare: impl FnMut(&str, &str) -> Ordering) {
        self.local
            .sort_by(|left, right| compare(left.id(), right.id()));
    }

    /// Remove a local row. Bundled rows stay; later rows move up by one.
    pub fn unload(&mut self, index: usize) -> Result<Descriptor, Error> {
        if index < BUNDLED.len() {
            return Err(Error::Analysis(
                "Bundled extensions cannot be unloaded".into(),
            ));
        }
        let local = index - BUNDLED.len();
        if local >= self.local.len() {
            return Err(Error::Analysis("Extension is no longer available".into()));
        }
        let removed = self.local.remove(local);
        if self.keys.as_deref() == Some(removed.id()) {
            self.keys = None;
        }
        Ok(removed)
    }

    fn add(&mut self, descriptor: Descriptor) -> Result<usize, Error> {
        let id = descriptor.id();
        if BUNDLED.iter().any(|(bundled, _, _)| *bundled == id)
            || self.local.iter().any(|entry| entry.id() == id)
        {
            return Err(Error::Analysis("Extension id is already registered".into()));
        }
        if self.local.len() == MAX_LOCAL_EXTENSIONS {
            return Err(Error::LimitExceeded {
                resource: "local extension catalog",
                limit: MAX_LOCAL_EXTENSIONS,
            });
        }
        let index = self.len();
        self.local.push(descriptor);
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instructions::{StaticTarget, TargetKind};

    #[test]
    fn every_row_command_has_the_name_it_parses_from() {
        let plain = PLAIN_COMMANDS.iter().map(RowCommand::Plain);
        for command in [
            RowCommand::View(ViewMode::Hex),
            RowCommand::View(ViewMode::Text),
            RowCommand::View(ViewMode::Code),
            RowCommand::CodeOrHex,
            RowCommand::Member(MemberView::SliceHex),
            RowCommand::Member(MemberView::SliceText),
            RowCommand::Member(MemberView::LogicalHex),
            RowCommand::Member(MemberView::LogicalText),
            RowCommand::MarkBlock,
            RowCommand::References,
        ]
        .into_iter()
        .chain(plain)
        {
            assert_eq!(RowCommand::parse(command.name()), Some(command));
            if let RowCommand::Plain(plain) = command {
                // The names are those of the command catalog.
                let known = crate::resolve_command(plain.name, &serde_json::Map::new());
                assert_eq!(known, Ok(plain.command));
            }
        }
        // A row cannot save, close or edit the file.
        for name in ["file.save", "file.close", "view.quit", "block.delete"] {
            assert_eq!(RowCommand::parse(name), None);
        }
    }
    use crate::formats::FileRange;
    use crate::{Command, Document, Editor, Effect, FileOffset, MemorySource};

    fn module(id: &str, operation: &str) -> String {
        format!(
            "hiewbie-extension 4\nkind=operation\nid={id}\nname=Fixture extension\noperation={operation}\n"
        )
    }

    #[test]
    fn catalog_rejects_bad_versions_escapes_duplicate_ids_and_excess_entries() {
        let mut catalog = Catalog::default();
        let initial = catalog.len();
        for invalid in [
            module("has space", "invert-block"),
            module("bad-version", "invert-block").replacen(" 4", " 1", 1),
            module("bad-operation", "run-program"),
            module("ansi", "invert-block").replace("Fixture", "\x1b[31m"),
            module("invert-block", "first-block-byte"),
            "x".repeat(MAX_MANIFEST_BYTES + 1),
        ] {
            assert!(catalog.register(&invalid).is_err());
            assert_eq!(catalog.len(), initial);
        }
        for index in 0..MAX_LOCAL_EXTENSIONS {
            assert_eq!(
                catalog
                    .register(&module(&format!("module-{index}"), "invert-block"))
                    .unwrap(),
                initial + index
            );
        }
        assert!(
            catalog
                .register(&module("overflow", "invert-block"))
                .is_err()
        );
        assert!(catalog.entry(usize::MAX).is_none());
    }

    fn analysis(lines: &[(&str, &str)]) -> String {
        let mut text = String::from("hiewbie-extension 4\nkind=plugin\n");
        for (key, value) in [
            ("id", "int3-runs"),
            ("name", "Int3 padding runs"),
            ("version", "1.0.0"),
            ("input", "window"),
        ] {
            let value = lines
                .iter()
                .find(|(replaced, _)| *replaced == key)
                .map_or(value, |(_, value)| value);
            text.push_str(&format!("{key}={value}\n"));
        }
        text
    }

    #[test]
    fn a_signature_can_leave_bytes_open() {
        let manifest = "hiewbie-extension 4\nkind=plugin\nid=image\nname=Image\nversion=1.0\n\
            input=document\nformat=1:E9????40\nformat=0:??4d\n";
        let Descriptor::Analysis(manifest) = Descriptor::parse(manifest).unwrap() else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(manifest.formats[0].bytes, [0xe9, 0, 0, 0x40]);
        assert_eq!(manifest.formats[0].any, 0b0110);
        assert_eq!(manifest.formats[1].any, 0b01);
        for (bytes, expected) in [
            (&[0, 0xe9, 1, 2, 0x40][..], true),
            (&[9, 0xe9, 0, 0, 0x40, 7], true),
            (&[0, 0xe9, 1, 2, 0x41], false),
            (&[0, 0xe8, 1, 2, 0x40], false),
            // The place of an open byte has to exist.
            (&[0, 0xe9, 1, 2], false),
            (b"xM", true),
            (b"M", false),
        ] {
            let source = crate::MemorySource::new(bytes.to_vec());
            let recognized = manifest.recognizes(&mut Document::new(source));
            assert_eq!(recognized, expected, "{bytes:x?}");
        }
    }

    #[test]
    fn analysis_sources_declare_behavior_without_claiming_an_identity() {
        let Descriptor::Analysis(manifest) = Descriptor::parse(&analysis(&[])).unwrap() else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(manifest.id, "int3-runs");
        assert_eq!(manifest.version, "1.0.0");
        assert_eq!(manifest.input, Input::Window);
        assert_eq!(manifest.identity, ArtifactIdentity::default());
        assert_eq!(manifest.edits, None);
        assert_eq!(manifest.integration, None);
        let Descriptor::Analysis(editing) =
            Descriptor::parse(&(analysis(&[]) + "capability=edit\r\n")).unwrap()
        else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(editing.edits, Some(EditCapability::Overwrite));
        // A module that reads the document itself can only replace ranges.
        for input in ["window", "document"] {
            let text = analysis(&[]).replace("input=window", &format!("input={input}"));
            let Descriptor::Analysis(resizing) =
                Descriptor::parse(&(text + "capability=resize\n")).unwrap()
            else {
                panic!("expected an analysis manifest");
            };
            assert_eq!(resizing.edits, Some(EditCapability::Resize));
        }
        for (line, kind) in [
            ("output=text\n", OutputKind::Text),
            ("storage=private\noutput=bytes\n", OutputKind::Bytes),
        ] {
            let Descriptor::Analysis(writer) = Descriptor::parse(&(analysis(&[]) + line)).unwrap()
            else {
                panic!("expected an analysis manifest");
            };
            assert_eq!(writer.output, Some(kind));
            assert_eq!(writer.edits, None);
        }
        assert!(!manifest.names && !manifest.storage && manifest.output.is_none());
        let document = analysis(&[]).replace("input=window", "input=document");
        let Descriptor::Analysis(reader) = Descriptor::parse(
            &(document.clone() + "format=0:504B0304\nformat=101:7573746172\nstorage=private\n"),
        )
        .unwrap() else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(reader.formats[1].offset, FileOffset::new(0x101));
        assert_eq!(reader.formats[1].bytes, b"ustar");
        assert_eq!(reader.formats[1].any, 0);
        assert!(reader.storage);
        for signatures in [
            "format=0\n".to_owned(),
            "format=0:\n".into(),
            "format=:50\n".into(),
            "format=0:5\n".into(),
            "format=0:5?\n".into(),
            "format=0:50?\n".into(),
            "format=0:????\n".into(),
            "format=0:5\u{e9}\n".into(),
            "format=??:50\n".into(),
            "format=+1:50\n".into(),
            "format=0:+550\n".into(),
            "format=10000000000000000:50\n".into(),
            format!("format=0:{}\n", "50".repeat(MAX_SIGNATURE_BYTES + 1)),
            "format=0:50\n".repeat(MAX_SIGNATURES + 1),
            "format=0:50\ncapability=resize\n".into(),
            "format=0:50\nargument=low:number:Low:0\n".into(),
        ] {
            let manifest = document.clone() + &signatures;
            assert!(Descriptor::parse(&manifest).is_err(), "{signatures}");
        }
        let Descriptor::Analysis(reader) = Descriptor::parse(
            &(analysis(&[])
                + "reads=names\nreads=image\nreads=view\nstorage=private\noutput=text\nrun=long\n"),
        )
        .unwrap() else {
            panic!("expected an analysis manifest");
        };
        assert!(reader.names && reader.image && reader.view && reader.storage);
        assert!(reader.long && !manifest.long && !manifest.image && !manifest.view);
        assert_eq!(
            reader.traits(),
            " · reads names, reads sections, fits the window, keeps data, has output, can take minutes"
        );
        assert!(manifest.verify_artifact(b"other bytes").is_err());
        let Descriptor::Analysis(block) =
            Descriptor::parse(&analysis(&[("input", "block")])).unwrap()
        else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(block.input, Input::Block);
        let document = analysis(&[("input", "document")]);
        let Ok(Descriptor::Analysis(parsed)) = Descriptor::parse(&document) else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(parsed.input, Input::Document);
        // An edit proposal needs the bytes the module received up front.
        let error = Descriptor::parse(&(document + "capability=edit\n")).unwrap_err();
        assert!(error.to_string().contains("input=block"), "{error}");
        for invalid in [
            analysis(&[("id", "Upper")]),
            analysis(&[("name", "")]),
            analysis(&[("version", "1.0.")]),
            analysis(&[("version", "v1")]),
            analysis(&[("input", "file")]),
            analysis(&[]) + "module=other.wasm\n",
            analysis(&[]) + "sha256=0000\n",
            analysis(&[]) + "capability=write\n",
            analysis(&[]) + "reads=files\n",
            analysis(&[]) + "reads=image\nreads=names\n",
            analysis(&[]) + "reads=image\nreads=image\n",
            analysis(&[]) + "reads=view\nreads=image\n",
            analysis(&[]) + "format=0:504B0304\n",
            analysis(&[]) + "storage=private\nreads=names\n",
            analysis(&[]) + "storage=shared\n",
            analysis(&[]) + "storage=private\nstorage=private\n",
            analysis(&[]) + "capability=edit\nstorage=private\n",
            analysis(&[]) + "output=file\n",
            analysis(&[]) + "output=text\noutput=bytes\n",
            analysis(&[]) + "output=text\nstorage=private\n",
            analysis(&[]) + "output=text\ncapability=edit\n",
            analysis(&[]) + "run=forever\n",
            analysis(&[]) + "run=long\noutput=text\n",
            analysis(&[]) + "argument=key:hex:Key:\nrun=long\n",
            analysis(&[]) + "argument=key:hex:Key\n",
            analysis(&[]) + "argument=key:bytes:Key:\n",
            analysis(&[]) + "argument=Key:hex:Key:\n",
            analysis(&[]) + "argument=key:hex::\n",
            analysis(&[]) + "argument=key:hex:A label that is too long.:\n",
            analysis(&[]) + "argument=key:hex:Key:5\n",
            analysis(&[]) + "argument=key:number:Key:twelve\n",
            analysis(&[]) + "argument=key:hex:Key:\nargument=key:hex:Other:\n",
            analysis(&[]) + "capability=edit\nargument=key:hex:Key:\n",
            analysis(&[]) + "argument=key:hex:Key:\noutput=text\n",
            analysis(&[]) + "capability=edit\ncapability=edit\n",
            analysis(&[]) + "capability=edit\nextra=1\n",
            analysis(&[]).replace("version=1.0.0\n", ""),
        ] {
            assert!(Descriptor::parse(&invalid).is_err(), "{invalid}");
        }
    }

    fn integrated(lines: &str) -> String {
        analysis(&[]) + lines
    }

    fn parsed(lines: &str) -> Result<AnalysisManifest, String> {
        match Descriptor::parse(&integrated(lines)) {
            Ok(Descriptor::Analysis(manifest)) => Ok(*manifest),
            Ok(_) => Err("not a plugin".into()),
            Err(error) => Err(error.to_string()),
        }
    }

    #[test]
    fn elf_code_needs_an_explicit_version_two_decoder_and_a_bounded_marker() {
        let decoder = "contributes=decoder@2\ndecoder=toy:Test:4:4:64\n";
        let line = "elf-code=toy:400:0201011201:0400A0FF:.note.test:00000007:CAFE\n";
        let valid = format!("{decoder}{line}");
        let manifest = parsed(&valid).unwrap();
        let declaration = &manifest.contributions.decoders[0];
        let required = declaration.elf_code.as_ref().unwrap();
        assert_eq!(required.ident, [2, 1, 1, 0x12, 1]);
        assert_eq!(required.bytes, [0xca, 0xfe]);
        assert!(declaration.machines.is_empty());
        for invalid in [
            valid.replace("decoder@2", "decoder@1"),
            valid.replace("toy:400", "absent:400"),
            valid.replace("400:", "65536:"),
            valid.replace("020101", "030101"),
            valid.replace("0400A0FF", "+400A0FF"),
            valid.replace("00000007", "00000008"),
            valid.replace("CAFE", "0"),
            valid.replace("CAFE", "Ã0"),
            valid.replace("CAFE", &"FF".repeat(65)),
            format!("{valid}{line}"),
            format!("{decoder}machine=toy:elf:400\n{line}"),
        ] {
            assert!(parsed(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_plugin_declares_each_point_with_its_version_and_its_decoders() {
        let manifest = parsed(
            "contributes=decoder@1\n\
             decoder=chip8:CHIP-8 (COSMAC: VIP):2:2:12\n\
             decoder=schip:SUPER-CHIP:2:1:16\n\
             cpu=chip8:cosmac-vip:COSMAC VIP\n\
             cpu=schip:schip-11:SUPER-CHIP 1.1\n\
             cpu=chip8:hp48:HP 48 CHIP-48\n\
             reads=image\n",
        )
        .unwrap();
        assert_eq!(
            manifest.contributions.points,
            [Contribution {
                point: ContributionPoint::Decoder,
                version: 1
            }]
        );
        let [chip8, schip] = &manifest.contributions.decoders[..] else {
            panic!("expected two decoders");
        };
        assert_eq!(
            (chip8.id.as_str(), chip8.name.as_str()),
            ("chip8", "CHIP-8 (COSMAC: VIP)")
        );
        assert_eq!(
            (chip8.longest, chip8.alignment, chip8.address_bits),
            (2, 2, 12)
        );
        assert_eq!(
            chip8
                .profiles
                .iter()
                .map(|profile| (profile.id.as_str(), profile.name.as_str()))
                .collect::<Vec<_>>(),
            [("cosmac-vip", "COSMAC VIP"), ("hp48", "HP 48 CHIP-48")]
        );
        assert_eq!(schip.profiles.len(), 1);
        assert!(manifest.image);
        assert!(manifest.traits().contains("decodes code"));
        let architectures = manifest.architectures();
        assert_eq!(architectures[1].name.as_str(), "int3-runs.schip");
        assert_eq!(architectures[1].index, 1);
        assert_eq!(
            architectures[0].profiles[1].name.as_str(),
            "int3-runs.chip8.hp48"
        );
        assert_eq!(architectures[0].address_end(), Some(0x1000));

        // Without the lines a manifest is as it was.
        let plain = parsed("").unwrap();
        assert_eq!(plain.contributions, Contributions::default());
        assert!(plain.architectures().is_empty());
    }

    fn document_plugin(lines: &str) -> Result<AnalysisManifest, String> {
        match Descriptor::parse(&(analysis(&[("input", "document")]) + lines)) {
            Ok(Descriptor::Analysis(manifest)) => Ok(*manifest),
            Ok(_) => Err("not a plugin".into()),
            Err(error) => Err(error.to_string()),
        }
    }

    #[test]
    fn a_plugin_declares_one_address_space_for_its_map() {
        let manifest = document_plugin(
            "format=0:42414E4B\n\
             contributes=decoder@1\n\
             contributes=address-map@2\n\
             decoder=toy:Toy CPU:3:1:16\n\
             address-space=cpu:Toy: CPU bus:16\n\
             reads=image\n",
        )
        .unwrap();
        assert_eq!(
            manifest
                .contributions
                .points
                .iter()
                .map(|point| point.point)
                .collect::<Vec<_>>(),
            [ContributionPoint::Decoder, ContributionPoint::AddressMap]
        );
        let space = manifest.contributions.address_space.as_ref().unwrap();
        assert_eq!(
            (space.id.as_str(), space.name.as_str(), space.address_bits),
            ("cpu", "Toy: CPU bus", 16)
        );
        assert!(manifest.traits().contains("maps addresses"));
        let [space] = &manifest.address_spaces()[..] else {
            panic!("expected one address space");
        };
        assert_eq!(space.name.as_str(), "int3-runs.cpu");
        assert_eq!(space.address_end(), Some(0x1_0000));
        assert_eq!(space.signatures, manifest.formats);
        assert!(parsed("").unwrap().address_spaces().is_empty());
    }

    #[test]
    fn address_space_lines_are_checked_and_errors_name_the_line() {
        let map = "contributes=address-map@2\n";
        for (lines, expected) in [
            (
                map,
                "contributes=address-map needs an address-space= line after it",
            ),
            (
                "address-space=cpu:CPU:16\n",
                "address-space=cpu:CPU:16: an address-space= line needs contributes=address-map before it",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu:CPU\n",
                "address-space=cpu:CPU: expected address-space=<id>:<name>:<address bits>",
            ),
            (
                "contributes=address-map@2\naddress-space=CPU:CPU:16\n",
                "an address space id has 1 to 15",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu::16\n",
                "an address space name has 1 to 40",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu:CPU:7\n",
                "address-space=cpu:CPU:7: an address has 8 to 64 bits",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu:CPU:65\n",
                "an address has 8 to 64 bits",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu:CPU:016\n",
                "an address has 8 to 64 bits",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu:CPU:16\naddress-space=ppu:PPU:14\n",
                "address-space=ppu:PPU:14: a module declares one address space",
            ),
            (
                "contributes=address-map@2\nreads=image\naddress-space=cpu:CPU:16\n",
                "contributes=address-map needs an address-space= line",
            ),
            (
                "contributes=address-map@2\naddress-space=cpu:CPU:16\nreads=image\ncpu=x:y:z\n",
                "cpu= is there twice",
            ),
        ] {
            let error = document_plugin(lines).unwrap_err();
            assert!(error.contains(expected), "{lines:?}: {error}");
        }
        // The map reads the document, so the plugin needs that input.
        let error = parsed("contributes=address-map@2\naddress-space=cpu:CPU:16\n").unwrap_err();
        assert!(
            error.contains("contributes=address-map needs input=document"),
            "{error}"
        );
        assert!(document_plugin("contributes=address-map@2\naddress-space=cpu:CPU:16\n").is_ok());
    }

    #[test]
    fn a_format_view_reads_the_document_and_leaves_values_to_the_command() {
        let manifest = document_plugin(
            "format=0:48444631\n\
             contributes=format-view@2\n\
             output=bytes\n\
             argument=query:text:Query:summary\n\
             capability=edit\n",
        )
        .unwrap();
        assert_eq!(manifest.edits, Some(EditCapability::Overwrite));
        assert_eq!(manifest.output, Some(OutputKind::Bytes));
        assert_eq!(manifest.arguments.len(), 1);
        let view = manifest.format_view().unwrap();
        assert_eq!(view.plugin.as_str(), "int3-runs");
        assert_eq!(view.title, "Int3 padding runs");
        assert_eq!(view.signatures, manifest.formats);
        assert!(manifest.traits().contains("shows F8 pages"));
        assert!(!manifest.traits().contains("opens with F8"));
        // Without signatures the view opens only when the user names it.
        let named = document_plugin("contributes=format-view@2\n").unwrap();
        assert!(named.format_view().unwrap().signatures.is_empty());
        assert!(parsed("").unwrap().format_view().is_none());
        for (lines, expected) in [
            (
                "format=0:48444631\ncontributes=format-view@2\ncapability=resize\n",
                "a format view proposes same-length edits: use capability=edit",
            ),
            // Without the point a format reader still cannot edit, and a
            // document module cannot use capability=edit.
            (
                "format=0:48444631\ncapability=edit\n",
                "capability=edit needs input=block or input=window, or contributes=format-view@2",
            ),
            // The keys of a screen come from the module.
            (
                "contributes=format-view@2\nkey=F5:Again:Ask again\n",
                "a format view takes no key= lines: its screens name their own keys",
            ),
        ] {
            let error = document_plugin(lines).unwrap_err();
            assert!(error.contains(expected), "{lines:?}: {error}");
        }
        let error = parsed("contributes=format-view@2\n").unwrap_err();
        assert!(
            error.contains("contributes=format-view needs input=document"),
            "{error}"
        );
    }

    #[test]
    fn a_map_names_the_decoder_and_the_label_of_its_addresses() {
        let map = |code: &str| {
            document_plugin(&format!(
                "format=0:4E45531A\n\
                 contributes=decoder@1\n\
                 contributes=address-map@2\n\
                 decoder=toy:Toy CPU:3:1:16\n\
                 address-space=cpu:CPU:16\n\
                 {code}"
            ))
        };
        for (lines, code, label) in [
            ("", None, None),
            ("code=toy\n", Some("int3-runs.toy"), None),
            ("label=TOY\n", None, Some("TOY")),
            ("code=toy\nlabel=TOY\n", Some("int3-runs.toy"), Some("TOY")),
            ("code=hiewbie.x86-16\n", Some("x86-16"), None),
            (
                "code=hiewbie.thumb:armv4t\nlabel=T\n",
                Some("thumb"),
                Some("T"),
            ),
        ] {
            let manifest = map(lines).unwrap();
            let [space] = &manifest.address_spaces()[..] else {
                panic!("expected one address space");
            };
            let mode = space.code.map(|code| code.mode.to_string());
            assert_eq!(mode.as_deref(), code);
            assert_eq!(space.label.as_deref(), label);
        }
        for (code, expected) in [
            (
                "code=other\n",
                "code=other: a code= line names the id of a decoder= line, or a decoder of the editor",
            ),
            ("code=toy\ncode=toy\n", "code= is there twice"),
            (
                "label=LONG\n",
                "a label= line has 1 to 3 printable ASCII characters",
            ),
            ("label=A B\n", "a label= line has 1 to 3"),
            ("label=TOY\ncode=toy\n", "code= is there twice, or after"),
            ("reads=image\ncode=toy\n", "code= is there twice, or after"),
        ] {
            let error = map(code).unwrap_err();
            assert!(error.contains(expected), "{code:?}: {error}");
        }
        let error = document_plugin("code=toy\n").unwrap_err();
        assert!(
            error.contains("a code= line needs an address-space= line before it"),
            "{error}"
        );
    }

    /// A command and a pixels view of a document module, after `lines`.
    fn pixel_plugin(lines: &str, view: &str, more: &str) -> Result<AnalysisManifest, String> {
        document_plugin(&format!(
            "{lines}command=show:-:Tiles:Show the tiles\n\
             placement=show:index\n\
             applies=show:document\n\
             {view}\
             subscribe=tiles:revision\n\
             {more}"
        ))
    }

    #[test]
    fn a_pixels_view_reads_the_document_and_may_edit_its_cells() {
        let manifest = pixel_plugin(
            "format=0:50585431\ncontributes=pixels@1\n",
            "view=tiles:show:CHR tiles:pixels\n",
            "capability=edit\n",
        )
        .unwrap();
        assert_eq!(manifest.edits, Some(EditCapability::Overwrite));
        let view = &manifest.integration.as_ref().unwrap().views[0];
        assert_eq!(view.kind, ResidentViewKind::Pixels);
        assert_eq!(view.kind.name(), "pixels");
        let views = manifest.pixel_views();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].name.as_str(), "int3-runs.tiles");
        assert_eq!(views[0].title, "CHR tiles");
        assert_eq!(views[0].signatures, manifest.formats);
        assert!(manifest.traits().contains("draws pixels"));
        assert!(!manifest.traits().contains("opens with F8"));
        // Other resident views may sit beside it; they are not pixel views.
        let mixed = pixel_plugin(
            "contributes=pixels@1\n",
            "view=tiles:show:CHR tiles:pixels\nview=list:show:Tile list:list\n",
            "subscribe=list:cursor\n",
        )
        .unwrap();
        assert_eq!(mixed.pixel_views().len(), 1);
        assert!(parsed("").unwrap().pixel_views().is_empty());
        for (lines, view, more, expected) in [
            (
                "",
                "view=tiles:show:CHR tiles:pixels\n",
                "",
                "view=tiles:show:CHR tiles:pixels: a pixels view needs contributes=pixels@1",
            ),
            (
                "contributes=pixels@1\n",
                "view=tiles:show:CHR tiles:list\n",
                "",
                "contributes=pixels@1 needs a view= line of the kind pixels",
            ),
            (
                "contributes=pixels@1\n",
                "view=sixteen-letters-x:show:CHR tiles:pixels\n",
                "",
                "view=sixteen-letters-x:show:CHR tiles:pixels: a pixels view id has 1 to 15",
            ),
            (
                "contributes=pixels@1\n",
                "view=tiles:show:CHR tiles:pixels\n",
                "capability=resize\n",
                "a pixels view proposes same-length edits: use capability=edit",
            ),
            (
                "format=0:50585431\ncontributes=pixels@1\nargument=a:text:A:\n",
                "view=tiles:show:CHR tiles:pixels\n",
                "",
                "a module that opens a format cannot ask for values",
            ),
        ] {
            let error = pixel_plugin(lines, view, more).unwrap_err();
            assert!(error.contains(expected), "{lines:?} {view:?}: {error}");
        }
        let error = document_plugin("contributes=pixels@1\n").unwrap_err();
        assert!(
            error.contains("contributes=pixels@1 needs a view= line of the kind pixels"),
            "{error}"
        );
        let error = parsed("contributes=pixels@1\n").unwrap_err();
        assert!(
            error.contains("contributes=pixels@1 needs input=document"),
            "{error}"
        );
        // Without a signature the view opens only when the user names it.
        let named = pixel_plugin(
            "contributes=pixels@1\n",
            "view=tiles:show:CHR tiles:pixels\n",
            "",
        )
        .unwrap();
        assert!(named.pixel_views()[0].signatures.is_empty());
        assert_eq!(named.edits, None);
    }

    #[test]
    fn an_assembler_is_declared_beside_a_decoder() {
        const LINES: &str = "contributes=assembler@1\ncontributes=decoder@2\n\
                             decoder=toy:Toy:4:2:16\n";
        let manifest = parsed(LINES).unwrap();
        assert_eq!(
            manifest.contributions.version(ContributionPoint::Assembler),
            Some(1)
        );
        assert_eq!(ContributionPoint::Assembler.name(), "assembler");
        assert!(
            manifest.traits().contains("decodes code, assembles code"),
            "{}",
            manifest.traits()
        );
        let decoder = parsed("contributes=decoder@1\ndecoder=toy:Toy:2:2:12\n").unwrap();
        assert!(!decoder.traits().contains("assembles"));
        for (lines, expected) in [
            (
                "contributes=assembler@1\n",
                "contributes=assembler@1 needs contributes=decoder@1 or contributes=decoder@2",
            ),
            (
                "contributes=assembler@2\n",
                "contributes=assembler@2: this version of hiewbie implements assembler@1",
            ),
            (
                "contributes=disassembler@1\n",
                "contributes=disassembler@1: unknown contribution point; this version of hiewbie \
                 implements decoder@1, decoder@2, assembler@1, address-map@2, format-view@2 and \
                 pixels@1",
            ),
        ] {
            let error = parsed(lines).unwrap_err();
            assert!(error.contains(expected), "{lines:?}: {error}");
        }
    }

    #[test]
    fn contribution_lines_are_checked_and_errors_name_the_line() {
        let decoder = "decoder=chip8:CHIP-8:2:2:12\n";
        for (lines, expected) in [
            (
                "contributes=decoder\n",
                "contributes=decoder: expected contributes=<point>@<version>",
            ),
            (
                "contributes=decoder@0\n",
                "contributes=decoder@0: the version of a point is a number from 1",
            ),
            ("contributes=decoder@01\n", "a number from 1"),
            (
                "contributes=decoder@3\n",
                "contributes=decoder@3: this version of hiewbie implements decoder@1 and decoder@2",
            ),
            (
                "contributes=pixels@2\n",
                "contributes=pixels@2: this version of hiewbie implements pixels@1",
            ),
            (
                "contributes=format-view@1\n",
                "contributes=format-view@1: this version of hiewbie implements format-view@2",
            ),
            (
                "contributes=address-map@1\n",
                "contributes=address-map@1: this version of hiewbie implements address-map@2",
            ),
            (
                "contributes=sound@1\n",
                "contributes=sound@1: unknown contribution point",
            ),
            (
                "contributes=decoder@1\ncontributes=decoder@1\n",
                "declares each point once",
            ),
            (
                "contributes=decoder@1\n",
                "contributes=decoder@1 needs at least one decoder= line",
            ),
            (
                decoder,
                "decoder=chip8:CHIP-8:2:2:12: a decoder= line needs contributes=decoder@1 or contributes=decoder@2 before it",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2\n",
                "expected decoder=<id>:<name>",
            ),
            (
                "contributes=decoder@1\ndecoder=Chip8:CHIP-8:2:2:12\n",
                "a decoder id has 1 to 15",
            ),
            (
                "contributes=decoder@1\ndecoder=sixteen-chars-xx:CHIP-8:2:2:12\n",
                "a decoder id has 1 to 15",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8::2:2:12\n",
                "a decoder name has 1 to 40",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:0:1:12\n",
                "the longest instruction is 1 to 15 bytes",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:16:1:12\n",
                "the longest instruction is 1 to 15 bytes",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:3:12\n",
                "the alignment is 1 to the longest",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:0:12\n",
                "the alignment is 1 to the longest",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:7\n",
                "an address has 8 to 64 bits",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:65\n",
                "an address has 8 to 64 bits",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:A:2:2:12\ndecoder=chip8:B:2:2:12\n",
                "two decoder= lines have the id chip8",
            ),
            (
                "contributes=decoder@1\ndecoder=a:A:1:1:8\ndecoder=b:B:1:1:8\ndecoder=c:C:1:1:8\ndecoder=d:D:1:1:8\ndecoder=e:E:1:1:8\n",
                "at most 4 decoders",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:12\ncpu=schip:vip:VIP\n",
                "cpu=schip:vip:VIP: a cpu= line names the id of a decoder= line",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:12\ncpu=chip8:VIP:VIP\n",
                "a profile id has 1 to 15",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:12\ncpu=chip8:vip\n",
                "expected cpu=<decoder>:<profile>:<name>",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:12\ncpu=chip8:vip:\n",
                "a profile name has 1 to 40",
            ),
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:12\ncpu=chip8:vip:A\ncpu=chip8:vip:B\n",
                "has a profile vip already",
            ),
            (
                "cpu=chip8:vip:VIP\n",
                "a cpu= line names the id of a decoder= line",
            ),
            // The order is fixed: contributes=, decoder=, cpu=, then reads=.
            (
                "contributes=decoder@1\ndecoder=chip8:CHIP-8:2:2:12\nreads=image\ncpu=chip8:vip:VIP\n",
                "cpu= is there twice, or after a line that it must precede, such as machine=",
            ),
            (
                "reads=image\ncontributes=decoder@1\n",
                "contributes= is there twice, or after a line that it must precede",
            ),
            (
                "reads=image\nodd=thumb:arm\n",
                "odd= is there twice, or after a line that it must precede, such as bundle=",
            ),
            (
                "reads=image\nbundle=ia64:16:5+41,46+41,87+41\n",
                "bundle= is there twice, or after a line that it must precede, such as context=",
            ),
        ] {
            let error = parsed(lines).unwrap_err();
            assert!(error.contains(expected), "{lines:?}: {error}");
        }
        let nine = (0..9)
            .map(|index| format!("cpu=chip8:p{index}:Profile {index}\n"))
            .collect::<String>();
        let error = parsed(&format!("contributes=decoder@1\n{decoder}{nine}")).unwrap_err();
        assert!(error.contains("cpu=chip8:p8:Profile 8: a decoder has at most 8 profiles"));
        // A long or unprintable line is shortened in the message.
        let error = parsed(&format!(
            "contributes=decoder@1\ndecoder=x:{}\u{7}:2:2:12\n",
            "N".repeat(80)
        ))
        .unwrap_err();
        assert!(error.contains("decoder=x:NNN"), "{error}");
        assert!(error.contains("..."));
        assert!(!error.contains('\u{7}'));
    }

    #[test]
    fn a_decoder_of_version_2_claims_machines_and_long_instructions() {
        let sixteen = (0..16)
            .map(|index| format!("cpu=toy:p{index}:Profile {index}\n"))
            .collect::<String>();
        let manifest = parsed(&format!(
            "contributes=decoder@2\n\
             decoder=toy:Toy:32:2:64\n\
             decoder=tiny:Tiny:1:1:16\n\
             {sixteen}\
             machine=toy:elf:65535\n\
             machine=toy:pe:60000:p15\n\
             machine=tiny:macho:4294967295\n\
             reads=image\n"
        ))
        .unwrap();
        assert_eq!(
            manifest.contributions.version(ContributionPoint::Decoder),
            Some(2)
        );
        let architectures = manifest.architectures();
        let [toy, tiny] = &architectures[..] else {
            panic!("expected two decoders");
        };
        assert_eq!((toy.version, toy.longest, toy.profiles.len()), (2, 32, 16));
        assert_eq!(toy.context_bytes(), 32);
        assert_eq!(
            toy.machines,
            [
                MachineBinding {
                    format: MachineFormat::Elf,
                    machine: 65535,
                    profile: None,
                },
                MachineBinding {
                    format: MachineFormat::Pe,
                    machine: 60000,
                    profile: Some(15),
                },
            ]
        );
        assert_eq!(tiny.machines[0].format, MachineFormat::MachO);
        assert_eq!(tiny.machines[0].machine, u32::MAX);
        // Version 1 receives no bytes before the address.
        let old = parsed("contributes=decoder@1\ndecoder=toy:Toy:15:1:64\n").unwrap();
        assert_eq!(old.architectures()[0].context_bytes(), 0);
    }

    #[test]
    fn odd_lines_give_a_decoder_the_code_at_odd_addresses() {
        let decoders = "contributes=decoder@2\n\
             decoder=wide:Wide:4:4:32\n\
             decoder=short:Short:4:2:32\n\
             decoder=micro:Micro:4:2:32\n\
             decoder=other:Other:4:2:32\n";
        let manifest = parsed(&format!(
            "{decoders}machine=wide:elf:1\nodd=wide:short\nodd=wide:micro\n"
        ))
        .unwrap();
        let architectures = manifest.architectures();
        let [wide, short, micro, other] = &architectures[..] else {
            panic!("expected four decoders");
        };
        assert_eq!(wide.odd, [short.name, micro.name]);
        assert_eq!(wide.even, None);
        for state in [short, micro] {
            assert_eq!((state.even, state.odd.len()), (Some(wide.name), 0));
        }
        assert_eq!(
            architectures
                .iter()
                .map(|a| a.has_states())
                .collect::<Vec<_>>(),
            [true, true, true, false]
        );
        // Bit 0 of a code target is the state, and that of data an address.
        let target = |architecture, kind| {
            let target = StaticTarget::new(architecture, kind, 0x101);
            (target.address.get(), target.odd)
        };
        assert_eq!(target(wide, TargetKind::Call), (0x100, true));
        assert_eq!(target(short, TargetKind::Branch), (0x100, true));
        assert_eq!(target(short, TargetKind::Read), (0x101, false));
        assert_eq!(target(other, TargetKind::Call), (0x101, false));

        for (lines, expected) in [
            (
                "odd=wide\n",
                "expected odd=<decoder>:<decoder of odd code addresses>",
            ),
            (
                "odd=wide:none\n",
                "names the ids of two decoder= lines before it",
            ),
            (
                "odd=wide:wide\n",
                "names the ids of two decoder= lines before it",
            ),
            (
                "odd=wide:short\nodd=wide:short\n",
                "a decoder of odd code addresses is in one odd= line",
            ),
            (
                "odd=wide:short\nodd=other:short\n",
                "a decoder of odd code addresses is in one odd= line",
            ),
            (
                "odd=wide:short\nodd=short:micro\n",
                "a decoder of odd code addresses is in one odd= line",
            ),
            (
                "odd=short:micro\nodd=wide:short\n",
                "a decoder of odd code addresses is in one odd= line",
            ),
        ] {
            let error = parsed(&format!("{decoders}{lines}")).unwrap_err();
            assert!(error.contains(expected), "{lines:?}: {error}");
        }
        let error =
            parsed("contributes=decoder@1\ndecoder=a:A:4:4:32\ndecoder=b:B:4:2:32\nodd=a:b\n")
                .unwrap_err();
        assert!(
            error.contains("odd=a:b: an odd= line needs contributes=decoder@2 before it"),
            "{error}"
        );
    }

    #[test]
    fn a_config_line_gives_a_decoder_the_file_of_the_user() {
        let toy = "contributes=decoder@2\ndecoder=toy:Toy:8:1:64\ndecoder=other:Other:4:4:64\n\
                   argument=table:file:Word table:\nargument=note:text:Note:\n\
                   argument=extra:file:Extra:optional\n";
        let manifest = parsed(&format!("{toy}config=toy:table\n")).unwrap();
        assert_eq!(manifest.contributions.decoders[0].config, Some(0));
        let architectures = manifest.architectures();
        assert_eq!(architectures[0].config.as_deref(), Some("Word table"));
        assert_eq!(architectures[1].config, None);

        for (line, expected) in [
            ("config=toy", "expected config=<decoder>:<argument>"),
            (
                "config=none:table",
                "names the id of a decoder= line before",
            ),
            (
                "config=toy:none",
                "names an argument= line of the kind file",
            ),
            (
                "config=toy:note",
                "names an argument= line of the kind file",
            ),
            (
                "config=toy:extra",
                "the file of a config= line is not optional",
            ),
            (
                "config=toy:table\nconfig=toy:table",
                "a decoder has one config= line",
            ),
        ] {
            let error = parsed(&format!("{toy}{line}\n")).unwrap_err();
            assert!(error.contains(expected), "{line}: {error}");
        }
        // The file says what these lines would say.
        for line in [
            "cpu=toy:a:Model A",
            "bundle=toy:8:0+30,30+34",
            "context=toy:64",
        ] {
            let lines = format!(
                "contributes=decoder@2\ndecoder=toy:Toy:8:1:64\n{line}\n\
                 argument=table:file:Word table:\nconfig=toy:table\n"
            );
            let error = parsed(&lines).unwrap_err();
            assert!(error.contains("has no cpu=, machine="), "{line}: {error}");
        }
        let error = parsed(
            "contributes=decoder@1\ndecoder=toy:Toy:8:1:64\n\
             argument=table:file:Word table:\nconfig=toy:table\n",
        )
        .unwrap_err();
        assert!(error.contains("needs contributes=decoder@2"), "{error}");
    }

    #[test]
    fn a_unit_line_gives_a_decoder_addresses_of_several_bytes() {
        let toy = "contributes=decoder@2\ndecoder=toy:Toy:4:2:16\n\
                   decoder=other:Other:4:4:64\n";
        let manifest = parsed(&format!("{toy}unit=toy:2\n")).unwrap();
        let architectures = manifest.architectures();
        let units = |at: usize| (architectures[at].unit, architectures[at].pointer_unit);
        assert_eq!((units(0), units(1)), ((2, 2), (1, 1)));
        // The machine can count bytes where its tools count words.
        let bytes = parsed(&format!("{toy}unit=toy:2:1\n")).unwrap();
        let architecture = &bytes.architectures()[0];
        assert_eq!((architecture.unit, architecture.pointer_unit), (2, 1));
        // The address space counts in units too, so its end is in bytes.
        assert_eq!(architectures[0].address_end(), Some(0x2_0000));

        let bytes = "an address unit has 2, 4 or 8 bytes";
        for (line, expected) in [
            ("unit=toy", "expected unit=<decoder>:<bytes>"),
            ("unit=missing:2", "a unit= line names the id of a decoder="),
            ("unit=toy:0", bytes),
            ("unit=toy:1", bytes),
            ("unit=toy:3", bytes),
            ("unit=toy:4", bytes),
            ("unit=toy:x", bytes),
            ("unit=toy:2:2", "count units, or bytes with :1"),
            ("unit=toy:2:1:1", "count units, or bytes with :1"),
            ("unit=other:2", "addresses of less than 32 bits"),
            ("unit=toy:2\nunit=toy:2", "a decoder has one unit= line"),
        ] {
            let error = parsed(&format!("{toy}{line}\n")).unwrap_err();
            assert!(error.contains(expected), "{line}: {error}");
        }
        let version_1 = "contributes=decoder@1\ndecoder=toy:Toy:2:2:16\nunit=toy:2\n";
        let error = parsed(version_1).unwrap_err();
        assert!(error.contains("needs contributes=decoder@2"), "{error}");
        // Code shows a bundle and its slots with byte addresses.
        let bundle = "contributes=decoder@2\ndecoder=toy:Toy:8:2:64\n\
                      bundle=toy:8:0+30,30+34\nunit=toy:2\n";
        let error = parsed(bundle).unwrap_err();
        assert!(error.contains("a decoder with a bundle= line"), "{error}");
        // A decoder with a file of the user and an address map count in bytes.
        let config = "argument=table:file:Word table:\nconfig=toy:table\n";
        let error = parsed(&format!("{toy}unit=toy:2\n{config}")).unwrap_err();
        let expected = "a decoder with a config= line has no unit= line";
        assert!(error.contains(expected), "{error}");
        let map = "format=0:4E45531A\ncontributes=decoder@2\ncontributes=address-map@2\n\
                   decoder=toy:Toy:4:2:16\nunit=toy:2\naddress-space=cpu:CPU:16\ncode=toy\n";
        let error = document_plugin(map).unwrap_err();
        let expected = "a code= line names a decoder without a unit= line";
        assert!(error.contains(expected), "{error}");
    }

    #[test]
    fn a_bundle_line_gives_a_decoder_its_slots() {
        let toy = "contributes=decoder@2\ndecoder=toy:Toy:8:4:64\n\
                   decoder=other:Other:4:4:64\n";
        let manifest = parsed(&format!("{toy}bundle=toy:8:0+30,30+34\n")).unwrap();
        let architectures = manifest.architectures();
        let layout = architectures[0].bundle.as_ref().unwrap();
        assert_eq!(layout.bytes, 8);
        assert_eq!(
            layout.slots,
            [
                SlotBits {
                    first: 0,
                    count: 30
                },
                SlotBits {
                    first: 30,
                    count: 34
                },
            ]
        );
        assert_eq!(architectures[1].bundle, None);

        let order = "the slots of a bundle are in order, do not overlap";
        let form = "expected bundle=<decoder>:<bytes>:<first bit>+<bits>,...";
        let size = "a bundle has 2, 4, 8, 16 or 32 bytes, as many as the longest";
        for (line, expected) in [
            ("bundle=toy:8", form),
            ("bundle=toy:8:0+30,30+34:", form),
            ("bundle=toy:8:0-30", form),
            ("bundle=toy:8:0+30,30+0", form),
            ("bundle=toy:8:00+30,30+34", form),
            (
                "bundle=none:8:0+30,30+34",
                "names the id of a decoder= line",
            ),
            ("bundle=toy:4:0+16,16+16", size),
            ("bundle=toy:6:0+16,16+16", size),
            ("bundle=other:8:0+30,30+34", size),
            ("bundle=toy:8:8+30,38+20", order),
            ("bundle=toy:8:0+30,29+34", order),
            ("bundle=toy:8:0+2,2+30", order),
            ("bundle=toy:8:0+30,30+35", order),
            ("bundle=toy:8:0+30,30+65535", order),
            ("bundle=toy:8:0+64", "a bundle has 2 to 8 slots"),
            (
                "bundle=toy:8:0+30,30+34\nbundle=toy:8:0+30,30+34",
                "a decoder has one bundle= line",
            ),
        ] {
            let error = parsed(&format!("{toy}{line}\n")).unwrap_err();
            assert!(error.contains(expected), "{line}: {error}");
        }
        let error =
            parsed("contributes=decoder@1\ndecoder=toy:Toy:8:4:64\nbundle=toy:8:0+30,30+34\n")
                .unwrap_err();
        assert!(
            error.contains("a bundle= line needs contributes=decoder@2 before it"),
            "{error}"
        );
    }

    #[test]
    fn a_context_line_gives_a_decoder_more_bytes_in_front() {
        let toy = "contributes=decoder@2\ndecoder=toy:Toy:4:1:24\ndecoder=other:Other:3:1:16\n";
        let manifest = parsed(&format!("{toy}context=toy:1024\nreads=image\n")).unwrap();
        let context: Vec<usize> = manifest
            .architectures()
            .iter()
            .map(|architecture| architecture.context_bytes())
            .collect();
        // Without the line it is one longest instruction.
        assert_eq!(context, [1024, 3]);

        let size = "the context is from the longest instruction to 1024 bytes";
        for (line, expected) in [
            ("context=toy", "expected context=<decoder>:<bytes>"),
            ("context=none:64", "names the id of a decoder= line before"),
            ("context=toy:3", size),
            ("context=toy:1025", size),
            ("context=toy:064", size),
            (
                "context=toy:64\ncontext=toy:64",
                "a decoder has one context= line",
            ),
            (
                "reads=image\ncontext=toy:64",
                "context= is there twice, or after a line that it must precede, such as unit=",
            ),
        ] {
            let error = parsed(&format!("{toy}{line}\n")).unwrap_err();
            assert!(error.contains(expected), "{line}: {error}");
        }
        let error =
            parsed("contributes=decoder@1\ndecoder=toy:Toy:4:1:24\ncontext=toy:64\n").unwrap_err();
        assert!(
            error.contains("context=toy:64: a context= line needs contributes=decoder@2 before it"),
            "{error}"
        );
    }

    #[test]
    fn machine_lines_are_checked_and_errors_name_the_line() {
        let toy = "contributes=decoder@2\ndecoder=toy:Toy:18:2:64\ncpu=toy:base:Base\n";
        for (line, expected) in [
            (
                "machine=toy:elf\n",
                "expected machine=<decoder>:<elf, pe or macho>:<value>",
            ),
            (
                "machine=toy:coff:1\n",
                "expected machine=<decoder>:<elf, pe or macho>:<value>",
            ),
            (
                "machine=toy:elf:0\n",
                "a machine value of elf is a decimal number from 1 to 65535",
            ),
            ("machine=toy:elf:0x10\n", "a decimal number from 1 to 65535"),
            (
                "machine=toy:pe:65536\n",
                "a machine value of pe is a decimal number from 1 to 65535",
            ),
            ("machine=toy:macho:4294967296\n", "from 1 to 4294967295"),
            (
                "machine=none:elf:1\n",
                "names the id of a decoder= line before it",
            ),
            ("machine=toy:elf:1:wide\n", "names a profile of its decoder"),
            (
                "machine=toy:elf:1\nmachine=toy:elf:1:base\n",
                "machine=toy:elf:1:base: two machine= lines have the same format and value",
            ),
        ] {
            let error = parsed(&format!("{toy}{line}")).unwrap_err();
            assert!(error.contains(expected), "{line:?}: {error}");
        }
        let many = (1..=33)
            .map(|value| format!("machine=toy:elf:{value}\n"))
            .collect::<String>();
        let error = parsed(&format!("{toy}{many}")).unwrap_err();
        assert!(
            error.contains("machine=toy:elf:33: a module has at most 32 machine= lines"),
            "{error}"
        );
        let error = parsed("contributes=decoder@1\ndecoder=toy:Toy:2:2:64\nmachine=toy:elf:1\n")
            .unwrap_err();
        assert!(
            error.contains(
                "machine=toy:elf:1: a machine= line needs contributes=decoder@2 before it"
            ),
            "{error}"
        );
        let error = parsed("contributes=decoder@2\ndecoder=toy:Toy:33:1:64\n").unwrap_err();
        assert!(
            error.contains("the longest instruction is 1 to 32 bytes"),
            "{error}"
        );
        let seventeen = (0..17)
            .map(|index| format!("cpu=toy:p{index}:Profile {index}\n"))
            .collect::<String>();
        let error = parsed(&format!(
            "contributes=decoder@2\ndecoder=toy:Toy:2:2:64\n{seventeen}"
        ))
        .unwrap_err();
        assert!(
            error.contains("a decoder has at most 16 profiles"),
            "{error}"
        );
    }

    #[test]
    fn plugin_declarations_include_namespaced_commands_and_resident_views() {
        let text = integrated(
            "argument=sum:choice:Checksum:CRC-32|CRC-16\n\
             command=checksum:sum:Checksum block:Compute a checksum of the marked block\n\
             command=open-map:-:File map:Open the resident byte map\n\
             placement=checksum:index,main,context\n\
             placement=open-map:main\n\
             applies=checksum:document,block,hex,code,ready\n\
             applies=open-map:document,idle\n\
             shortcut=checksum:Ctrl+Shift+S\n\
             view=map:open-map:File map:map\n\
             subscribe=map:cursor,selection,revision,mode,focus,size\n",
        );
        let Descriptor::Analysis(manifest) = Descriptor::parse(&text).unwrap() else {
            panic!("expected an analysis manifest");
        };
        let integration = manifest.integration.as_ref().unwrap();
        assert_eq!(integration.commands.len(), 2);
        let checksum = &integration.commands[0];
        assert_eq!(
            checksum.full_id(&manifest.id),
            "extension.int3-runs.checksum"
        );
        assert_eq!(checksum.arguments, [0]);
        assert_eq!(
            checksum.placements,
            [
                CommandPlacement::Index,
                CommandPlacement::Main,
                CommandPlacement::Context
            ]
        );
        assert_eq!(checksum.applicability.block, Some(true));
        assert_eq!(
            checksum.applicability.modes,
            [ViewMode::Hex, ViewMode::Code]
        );
        assert!(checksum.applicability.document && checksum.applicability.ready);
        assert_eq!(checksum.shortcut.as_deref(), Some("Ctrl+Shift+S"));
        let context = ExtensionCommandContext {
            document: true,
            block: true,
            mode: ViewMode::Hex,
            format: false,
            writable: true,
            idle: true,
            ready: true,
        };
        assert_eq!(checksum.unavailable_reason(context), None);
        assert_eq!(
            checksum.unavailable_reason(ExtensionCommandContext {
                block: false,
                ..context
            }),
            Some("Mark a block first")
        );
        let view = &integration.views[0];
        assert_eq!(view.full_id(&manifest.id), "extension-view.int3-runs.map");
        assert_eq!(view.command, 1);
        assert_eq!(view.kind, ResidentViewKind::Map);
        assert_eq!(
            view.subscriptions,
            [
                ContextEvent::Cursor,
                ContextEvent::Selection,
                ContextEvent::Revision,
                ContextEvent::Mode,
                ContextEvent::Focus,
                ContextEvent::Size,
            ]
        );

        let mut catalog = Catalog::default();
        catalog.register_analysis(manifest).unwrap();
        assert_eq!(catalog.commands().count(), 2);
        let registered = catalog.command("extension.int3-runs.checksum").unwrap();
        assert_eq!(registered.command.name, "Checksum block");
        assert!(catalog.command("int3-runs.checksum").is_none());

        let other = text.replace("id=int3-runs", "id=other");
        let Descriptor::Analysis(other) = Descriptor::parse(&other).unwrap() else {
            panic!("expected another analysis manifest");
        };
        catalog.register_analysis(other).unwrap();
        assert_eq!(catalog.shortcut_conflicts(), ["Ctrl+Shift+S"]);
    }

    #[test]
    fn integrated_declarations_are_versioned_and_complete() {
        let source =
            analysis(&[]) + "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\n";
        assert!(Descriptor::parse(&source).is_ok());
        for version in [1, 2, 3, 5] {
            assert!(
                Descriptor::parse(&source.replacen(
                    "extension 4",
                    &format!("extension {version}"),
                    1
                ))
                .is_err()
            );
        }

        let good = "command=run:-:Run:Run it\n\
                    placement=run:index\n\
                    applies=run:document\n";
        for invalid in [
            "placement=run:index\n",
            "command=run:-:Run:Run it\napplies=run:document\n",
            "command=run:-:Run:Run it\nplacement=run:index\n",
            "command=run:missing:Run:Run it\nplacement=run:index\napplies=run:document\n",
            "command=run:-:Run:Run it\ncommand=run:-:Other:Other\nplacement=run:index\napplies=run:document\n",
            "command=run:-:Run:Run it\nplacement=run:index,context,context\napplies=run:document\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:block,no-block\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:format\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\nshortcut=run:Ctrl+Ctrl+X\n",
            "command=one:-:One:One command\ncommand=two:-:Two:Two command\nplacement=one:index\nplacement=two:index\napplies=one:document\napplies=two:document\nshortcut=one:Alt+X\nshortcut=two:Alt+X\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\nview=map:missing:Map:map\nsubscribe=map:cursor\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\nview=run:run:Map:map\nsubscribe=run:cursor\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\nview=map:run:Map:map\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\nview=map:run:Map:map\nsubscribe=map:cursor,cursor\n",
            "command=run:-:Run:Run it\nplacement=run:index\napplies=run:document\nview=map:run:Map:canvas\nsubscribe=map:cursor\n",
        ] {
            assert!(
                Descriptor::parse(&integrated(invalid)).is_err(),
                "{invalid}"
            );
        }
        assert!(Descriptor::parse(&integrated(good)).is_ok());
    }

    #[test]
    fn a_view_names_the_function_keys_that_the_editor_leaves_free() {
        let codes = [
            ("F5", 261),
            ("F9", 265),
            ("Shift+F6", 518),
            ("Ctrl+F7", 775),
            ("Alt+F9", 1033),
        ];
        for (name, code) in codes {
            let key = ActionKey::parse(name).unwrap();
            assert_eq!((key.to_string().as_str(), key.code()), (name, code));
        }
        for name in [
            "",
            "F",
            "F1",
            "F2",
            "F3",
            "F4",
            "F8",
            "F10",
            "F55",
            "f5",
            "5",
            "+F5",
            "shift+F5",
            "Shift+",
            "Shift+Alt+F5",
            "F5 ",
        ] {
            assert_eq!(ActionKey::parse(name), None, "{name}");
        }

        let parse = |lines: &str| match Descriptor::parse(&(analysis(&[]) + lines)) {
            Ok(Descriptor::Analysis(manifest)) => Ok(manifest.actions),
            Ok(_) => panic!("expected an analysis manifest"),
            Err(error) => Err(error.to_string()),
        };
        let long = "a".repeat(MAX_ACTION_HELP);
        let actions = parse(&format!(
            "key=F5:Again:Ask: again\nkey=Alt+F5:Unfold:{long}\ncapability=edit\n"
        ))
        .unwrap();
        let shown: Vec<_> = actions
            .iter()
            .map(|action| (action.label.as_str(), action.description.as_str()))
            .collect();
        assert_eq!(shown, [("Again", "Ask: again"), ("Unfold", long.as_str())]);

        for lines in [
            "key=F5:Again\n",
            "key=F5::Ask again\n",
            "key=F5:Again:\n",
            "key=F5:Toolong:Ask again\n",
            "key=F5: Again:Ask again\n",
            "key=F5:Again:Ask again \n",
            "key=F5:\u{e9}:Ask again\n",
            "key=F8:Again:Ask again\n",
            "key=F5:Again:Ask again\nkey=F5:Other:Ask another\n",
            &format!("key=F5:Again:{long}a\n"),
        ] {
            let error = parse(lines).unwrap_err();
            assert!(
                error.contains("expected key=F5:label:description"),
                "{lines}: {error}"
            );
        }
        let keys = |count| {
            ["", "Shift+", "Ctrl+"]
                .iter()
                .flat_map(|layer| [5, 6, 7, 9].map(|slot| format!("key={layer}F{slot}:Do:Do it\n")))
                .take(count)
                .collect::<String>()
        };
        assert_eq!(parse(&keys(MAX_ACTIONS)).unwrap().len(), MAX_ACTIONS);
        let error = parse(&keys(MAX_ACTIONS + 1)).unwrap_err();
        assert!(error.contains("8 keys"), "{error}");
        for (lines, problem) in [
            (
                "capability=edit\nkey=F5:Again:Ask again\n",
                "key= is there twice, or after",
            ),
            (
                "argument=low:number:Low:0\nrun=long\n",
                "precede, such as uses=",
            ),
            (
                "storage=private\nstorage=private\n",
                "storage= is there twice",
            ),
            ("asks=F5:low\n", "expected asks="),
            ("capability=edit\ncapability=edit\n", "one capability= line"),
            ("color=red\n", "unexpected extra line"),
        ] {
            let error = parse(lines).unwrap_err();
            assert!(error.contains(problem), "{lines}: {error}");
        }
    }

    #[test]
    fn a_function_key_can_ask_for_an_argument_again() {
        let parse = |lines: &str| match Descriptor::parse(&(analysis(&[]) + lines)) {
            Ok(Descriptor::Analysis(manifest)) => Ok(manifest),
            Ok(_) => panic!("expected an analysis manifest"),
            Err(error) => Err(error.to_string()),
        };
        let head = "argument=list:file:List:\nargument=filter:text:Filter:a\n\
            key=F5:Again:Ask again\nkey=F7:Filter:Show fewer rows\n";
        let manifest = parse(&format!("{head}asks=F7:filter\n")).unwrap();
        let key = |name| ActionKey::parse(name).unwrap();
        assert_eq!(manifest.action(key("F5")).unwrap().asks, None);
        let action = manifest.action(key("F7")).unwrap();
        assert_eq!(action.asks, Some(1));
        assert_eq!(manifest.asking(action).unwrap().default_arguments(), ["a"]);
        assert!(manifest.action(key("F6")).is_none());
        assert!(
            manifest
                .asking(manifest.action(key("F5")).unwrap())
                .is_none()
        );
        for lines in [
            "asks=F7\n",
            "asks=F6:filter\n",
            "asks=F7:other\n",
            // A file is chosen before the run.
            "asks=F7:list\n",
            "asks=F7:filter\nasks=F7:filter\n",
        ] {
            let error = parse(&format!("{head}{lines}")).unwrap_err();
            assert!(error.contains("expected asks=F5:id"), "{lines}: {error}");
        }
    }

    #[test]
    fn a_program_is_a_bare_name_with_arguments() {
        for command in [
            "file",
            "file --brief {document}",
            "python3.12 -m json.tool {document}",
            "x86_64-elf-objdump --file={document}",
            "g++",
        ] {
            assert!(valid_command(command), "{command}");
        }
        for command in [
            "",
            " file",
            "file ",
            "file  --brief",
            "file\t--brief",
            "./file",
            "/usr/bin/file",
            "C:\\file",
            "..",
            ".file",
            "-file",
            "{document}",
            "file.exe",
            "file.BAT {document}",
            "fil\u{e9}",
            "file \u{e9}",
        ] {
            assert!(!valid_command(command), "{command}");
        }
        assert!(!valid_command(&format!(
            "file {}",
            "a".repeat(MAX_COMMAND_BYTES)
        )));

        let parse = |text: String| match Descriptor::parse(&text) {
            Ok(Descriptor::Analysis(manifest)) => Ok(*manifest),
            Ok(_) => panic!("expected an analysis manifest"),
            Err(error) => Err(error.to_string()),
        };
        let programs = |lines: &str| parse(analysis(&[("input", "document")]) + lines);
        let manifest =
            programs("http=https://example.com\nprogram=a {document}\nprogram=a\n").unwrap();
        assert_eq!(manifest.programs, ["a {document}", "a"]);
        assert!(manifest.traits().contains("sends requests, runs programs"));
        assert_eq!(
            manifest.protected_effects(),
            "sending requests or running programs"
        );
        for (lines, reason) in [
            ("program=a\nprogram=a\n", "expected a new program="),
            (
                "program=1\nprogram=2\nprogram=3\nprogram=4\nprogram=5\n",
                "4 programs",
            ),
            (
                "program=a\nhttp=https://example.com\n",
                "http= is there twice, or after",
            ),
            ("uses=base64:1\nprogram=a\n", "uses a service"),
        ] {
            let error = programs(lines).unwrap_err();
            assert!(error.contains(reason), "{lines}: {error}");
        }
        // A program cannot get more of the file than the manifest says.
        let window = |command: &str| parse(format!("{}program={command}\n", analysis(&[])));
        assert!(window("a").is_ok());
        let error = window("a --file={document}").unwrap_err();
        assert!(error.contains("needs input=document"), "{error}");
    }

    #[test]
    fn links_and_the_file_time_have_lines_of_their_own() {
        let manifest = |lines: &str| match Descriptor::parse(&(analysis(&[]) + lines)) {
            Ok(Descriptor::Analysis(manifest)) => Ok(*manifest),
            Ok(_) => unreachable!(),
            Err(error) => Err(error.to_string()),
        };
        let both = manifest(
            "http=https://a.example\nlink=https://a.example\nlink=http://localhost:8080\n\
             program=a\nwrites=modified-time\n",
        );
        let both = both.unwrap();
        assert_eq!(both.links, ["https://a.example", "http://localhost:8080"]);
        assert!(both.modified_time);
        assert!(both.traits().ends_with("has links, sets the time"));
        let alone = manifest("link=https://a.example\nkey=F5:Again:Ask again\n").unwrap();
        assert!(!alone.modified_time);
        // The user decides about each link, so nothing is saved or asked again.
        assert!(!alone.needs_decisions() && !alone.asks_during_run());
        // A link in a file format view is fine: opening the view does nothing.
        assert_eq!(alone.actions.len(), 1);
        for (lines, reason) in [
            (
                "link=https://a.example\nlink=https://a.example\n",
                "expected a new",
            ),
            ("link=https://a.example/path\n", "expected a new"),
            ("link=http://a.example\n", "expected a new"),
            ("writes=bytes\n", "the only writes= line"),
            (
                "writes=modified-time\nlink=https://a.example\n",
                "link= is there twice, or after",
            ),
            (
                "link=https://a.example\nhttp=https://a.example\n",
                "precede, such as link=",
            ),
        ] {
            let error = manifest(lines).unwrap_err();
            assert!(error.contains(reason), "{lines}: {error}");
        }
    }

    #[test]
    fn a_server_is_written_as_a_browser_writes_an_origin() {
        for origin in [
            "https://example.com",
            "https://a-b.example.com:8443",
            "https://localhost",
            "https://192.0.2.7",
            "http://127.0.0.1",
            "http://localhost:8080",
            "http://[::1]:65535",
        ] {
            assert!(valid_origin(origin), "{origin}");
        }
        for origin in [
            "",
            "https://",
            "example.com",
            "ftp://example.com",
            "https://example.com/",
            "https://example.com/path",
            "https://user@example.com",
            "https://example.com:443",
            "https://example.com:",
            "https://example.com:0443",
            "https://example.com:65536",
            "https://example.com:+1",
            "https://Example.com",
            "https://ex\u{e4}mple.com",
            "https://example..com",
            "https://example.com.",
            "https://-example.com",
            "https://*.example.com",
            "https://[::2]",
            "http://[::1]x",
            "http://example.com",
            "http://127.0.0.1:80",
            "http://192.168.0.1",
        ] {
            assert!(!valid_origin(origin), "{origin}");
        }
        let long = format!("https://{}.com", ["a"; 64].join("."));
        assert!(!valid_origin(&long));

        let origins = |lines: &str| match Descriptor::parse(&(analysis(&[]) + lines)) {
            Ok(Descriptor::Analysis(manifest)) => Ok(manifest.origins),
            Ok(_) => panic!("expected an analysis manifest"),
            Err(error) => Err(error.to_string()),
        };
        assert_eq!(
            origins("argument=id:text:ID:\nhttp=https://example.com\ncapability=edit\n"),
            Ok(vec!["https://example.com".into()])
        );
        let many: String = (0..9)
            .map(|index| format!("http=https://{index}.example\n"))
            .collect();
        assert_eq!(
            origins(many.trim_end_matches("http=https://8.example\n"))
                .unwrap()
                .len(),
            8
        );
        for (lines, reason) in [
            (many.as_str(), "8 servers"),
            (
                "http=https://example.com\nhttp=https://example.com\n",
                "expected a new http=",
            ),
            (
                "uses=base64:1\nhttp=https://example.com\n",
                "uses a service",
            ),
            (
                "capability=edit\nhttp=https://example.com\n",
                "http= is there twice, or after",
            ),
        ] {
            let error = origins(lines).unwrap_err();
            assert!(error.contains(reason), "{lines}: {error}");
        }
    }

    #[test]
    fn local_entries_unload_and_bundled_entries_stay() {
        let mut catalog = Catalog::default();
        let first = catalog
            .register(
                "hiewbie-extension 4\nkind=operation\nid=one\nname=One\noperation=invert-block\n",
            )
            .unwrap();
        catalog
            .register(
                "hiewbie-extension 4\nkind=operation\nid=two\nname=Two\noperation=invert-block\n",
            )
            .unwrap();
        assert_eq!(catalog.id(0), Some("first-block-byte"));
        assert_eq!(catalog.id(first), Some("one"));
        assert!(catalog.unload(0).is_err());
        assert_eq!(catalog.unload(first).unwrap().id(), "one");
        assert_eq!(catalog.id(first), Some("two"));
        assert!(catalog.unload(first + 1).is_err());
        // An unloaded id can be registered again.
        catalog
            .register(
                "hiewbie-extension 4\nkind=operation\nid=one\nname=One\noperation=invert-block\n",
            )
            .unwrap();
        assert_eq!(catalog.len(), BUNDLED.len() + 2);
    }

    const RUSSIAN: &str = include_str!("../../../examples/key-maps/russian-keys.manifest");
    const BOXES: &str = include_str!("../../../examples/key-maps/box-drawing.manifest");

    #[test]
    fn one_key_map_at_a_time_changes_what_a_key_types() {
        let mut catalog = Catalog::default();
        assert_eq!(catalog.toggle_keys(0), None);
        let russian = catalog.register(RUSSIAN).unwrap();
        let boxes = catalog.register(BOXES).unwrap();
        catalog
            .register(include_str!(
                "../../../examples/key-maps/ukrainian-keys.manifest"
            ))
            .unwrap();
        let typed = |catalog: &Catalog, text: &str| -> String {
            text.chars().map(|key| catalog.typed(key)).collect()
        };
        assert_eq!(typed(&catalog, "Ghbdtn? 7"), "Ghbdtn? 7");

        assert_eq!(
            catalog.toggle_keys(russian).unwrap(),
            "Russian keyboard: on for typed text until you turn it off in the same way"
        );
        assert!(matches!(
            catalog.entry(russian),
            Some(Entry::Keys { on: true, .. })
        ));
        assert_eq!(typed(&catalog, "Ghbdtn? 7"), "Привет, 7");
        // A character that no map names stays what it is.
        assert_eq!(typed(&catalog, "é"), "é");

        catalog.toggle_keys(boxes).unwrap();
        assert!(matches!(
            catalog.entry(russian),
            Some(Entry::Keys { on: false, .. })
        ));
        assert_eq!(typed(&catalog, "789G"), "┌┬┐G");
        assert_eq!(
            catalog.toggle_keys(boxes).unwrap(),
            "Box drawing characters: off"
        );
        assert_eq!(typed(&catalog, "789G"), "789G");

        // Unloading the map turns it off, and the same file does not come back on.
        catalog.toggle_keys(russian).unwrap();
        assert_eq!(catalog.unload(russian).unwrap().name(), "Russian keyboard");
        assert_eq!(typed(&catalog, "Ghbdtn"), "Ghbdtn");
        catalog.register(RUSSIAN).unwrap();
        assert_eq!(typed(&catalog, "Ghbdtn"), "Ghbdtn");
        // Unloading another entry does not touch it.
        let russian = catalog.len() - 1;
        catalog.toggle_keys(russian).unwrap();
        catalog.unload(russian - 1).unwrap();
        assert_eq!(typed(&catalog, "Ghbdtn"), "Привет");
    }

    #[test]
    fn a_key_map_names_each_key_once_and_types_printable_characters() {
        let parse = |lines: &str| {
            Descriptor::parse(&format!(
                "hiewbie-extension 4\nkind=key-map\nid=keys\nname=Keys\n{lines}"
            ))
        };
        let Ok(Descriptor::Keys(map)) = parse("map=ab  b\r\nmap=~ \u{451}\r\n") else {
            panic!("expected a key map");
        };
        // The text after the first space can have spaces of its own.
        assert_eq!((map.typed('a'), map.typed('b')), (' ', 'b'));
        assert_eq!(map.typed('~'), 'ё');

        let many = "map=a b\n".repeat(MAX_KEY_MAP_LINES + 1);
        for (lines, reason) in [
            ("", "1 to 16 lines"),
            ("map=\n", "1 to 16 lines"),
            ("map=ab\n", "1 to 16 lines"),
            ("map= a\n", "1 to 16 lines"),
            ("map=a b\nhelp=x\n", "1 to 16 lines"),
            ("map=ab c\n", "as many characters"),
            ("map=a bc\n", "as many characters"),
            ("map=aa bc\n", "names a key twice"),
            (&many, "names a key twice"),
            ("map=a \t\n", "printable"),
            ("map=a \u{202e}\n", "printable"),
        ] {
            let error = parse(lines).unwrap_err().to_string();
            assert!(error.contains(reason), "{lines:?}: {error}");
        }
        // A key is an ASCII character, so its bytes are its length.
        assert!(parse("map=ё e\n").is_err());
        let lines: String = ('!'..='~')
            .collect::<Vec<_>>()
            .chunks(6)
            .map(|keys| {
                let keys: String = keys.iter().collect();
                format!("map={keys} {keys}\n")
            })
            .collect();
        assert!(parse(&lines).is_ok());
    }

    #[test]
    fn help_comes_last_in_a_manifest_and_stays_inside_its_frame() {
        let parse = |lines: &str| Descriptor::parse(&(analysis(&[]) + lines));
        let help = |lines: &str| match parse(lines).unwrap() {
            Descriptor::Analysis(manifest) => manifest.help,
            _ => panic!("expected an analysis manifest"),
        };
        assert!(help("").is_empty());
        assert_eq!(
            help("capability=edit\nhelp=Первая строка\r\nhelp=\nhelp=  a=b: c|d  \n"),
            ["Первая строка", "", "  a=b: c|d  "]
        );
        let line = |text: &str| format!("help={text}\n");
        let longest = line(&"я".repeat(MAX_HELP_CHARS));
        let full = longest.repeat(MAX_HELP_LINES);
        assert_eq!(help(&full).len(), MAX_HELP_LINES);
        assert!(analysis(&[]).len() + full.len() <= MAX_MANIFEST_BYTES);
        for bad in [
            "help=one\ncapability=edit\n",
            "help=one\n\nhelp=two\n",
            "help\n",
            &(full + "help=\n"),
            &line(&"x".repeat(MAX_HELP_CHARS + 1)),
            &line("a\tb"),
            &line("\u{1b}[31mred"),
            &line("\u{202e}txet"),
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        // A service shows what it is for, and has nothing else after its name.
        let service = analysis(&[]).replace("input=window", "input=request");
        let service =
            |lines: &str| Descriptor::parse(&format!("{service}provides=base64:1\n{lines}"));
        assert!(service("help=Decodes base64.\n").is_ok());
        assert!(service("storage=private\nhelp=Decodes base64.\n").is_err());
    }

    #[test]
    fn analysis_entries_register_only_with_their_module() {
        let mut catalog = Catalog::default();
        let manifest = analysis(&[]);
        assert!(catalog.register(&manifest).is_err());
        let Descriptor::Analysis(parsed) = Descriptor::parse(&manifest).unwrap() else {
            panic!("expected an analysis manifest");
        };
        let index = catalog.register_analysis(parsed.clone()).unwrap();
        let entry = catalog.entry(index).unwrap();
        assert_eq!(entry, Entry::Analysis(&parsed));
        assert_eq!(entry.name(), "Int3 padding runs");
        assert_eq!(entry.description(), "Analyze up to 64 KiB from the cursor");
        assert!(catalog.register_analysis(parsed).is_err());
        assert!(
            catalog
                .register(&module("int3-runs", "invert-block"))
                .is_err()
        );
    }

    #[test]
    fn analysis_input_copies_the_block_or_the_bytes_from_the_cursor() {
        let mut bytes = vec![0x5a; MAX_EXTENSION_BYTES + 0x10];
        bytes[2] = 0xcc;
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
        assert!(editor.extension_input(Input::Block).is_err());
        let (offset, window) = editor.extension_input(Input::Window).unwrap();
        assert_eq!((offset.get(), window.len()), (0, MAX_EXTENSION_BYTES));
        assert_eq!(window[2], 0xcc);
        let end = (MAX_EXTENSION_BYTES + 0x0c) as u64;
        editor
            .dispatch(Command::Goto(FileOffset::new(end)))
            .unwrap();
        let (offset, window) = editor.extension_input(Input::Window).unwrap();
        assert_eq!((offset.get(), window.len()), (end, 4));

        editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        assert!(editor.extension_input(Input::Block).is_err());
        editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        let (offset, block) = editor.extension_input(Input::Block).unwrap();
        assert_eq!(
            (offset.get(), block.as_slice()),
            (1, &[0x5a, 0xcc, 0x5a][..])
        );

        editor.dispatch(Command::SelectWholeBlock).unwrap();
        assert!(matches!(
            editor.extension_input(Input::Block),
            Err(Error::LimitExceeded {
                resource: "extension block",
                ..
            })
        ));
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn a_document_module_reads_pending_bytes_of_one_revision() {
        let mut empty = Editor::new(Document::new(MemorySource::new(Vec::new())), true);
        assert!(empty.extension_input(Input::Document).is_err());

        let mut editor = Editor::new(Document::new(MemorySource::new(b"abcdef".to_vec())), true);
        editor.dispatch(Command::Goto(FileOffset::new(4))).unwrap();
        // No bytes are copied up front, and offsets count from the file start.
        assert_eq!(
            editor.extension_input(Input::Document).unwrap(),
            (FileOffset::new(0), Vec::new())
        );
        editor
            .document_mut()
            .overwrite(FileOffset::new(2), b"X")
            .unwrap();
        let revision = editor.document().revision().unwrap();
        let mut out = [0; 3];
        editor
            .read_for_extension(&revision, FileOffset::new(1), &mut out)
            .unwrap();
        assert_eq!(&out, b"bXd");
        assert!(
            editor
                .read_for_extension(&revision, FileOffset::new(4), &mut out)
                .is_err()
        );

        // An edit after the start of the run ends the reads of that run.
        out = [0; 3];
        editor
            .document_mut()
            .overwrite(FileOffset::new(0), b"Y")
            .unwrap();
        let error = editor
            .read_for_extension(&revision, FileOffset::new(1), &mut out)
            .unwrap_err();
        assert!(error.to_string().contains("changed"), "{error}");
        assert_eq!(out, [0; 3]);
    }

    #[test]
    fn row_commands_are_checked_before_anything_moves() {
        let range = |offset, len| FileRange {
            offset: FileOffset::new(offset),
            len,
        };
        // A short jump at 4 goes to 10h.
        let mut bytes = vec![0x90; 0x40];
        bytes[4..6].copy_from_slice(&[0xeb, 0x0a]);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
        let revision = editor.document().revision().unwrap();
        let mark = RowCommand::MarkBlock;
        let hex = RowCommand::View(ViewMode::Hex);

        // Text view has no byte blocks and no reference search.
        editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        for command in [mark, RowCommand::References] {
            assert!(
                editor
                    .prepare_extension_command(&revision, Some(range(0x10, 2)), command)
                    .is_err()
            );
        }
        assert_eq!(editor.cursor(), FileOffset::new(0));
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        for outside in [range(0x3f, 2), range(0, 0), range(u64::MAX, 2)] {
            assert!(matches!(
                editor.prepare_extension_command(&revision, Some(outside), hex),
                Err(Error::OutOfBounds { .. })
            ));
        }

        // Checking starts nothing; the returned commands do the work.
        let commands = editor
            .prepare_extension_command(&revision, Some(range(0x10, 2)), RowCommand::References)
            .unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert!(editor.reference_list().is_none());
        for command in commands {
            editor.dispatch(command).unwrap();
        }
        assert_eq!(editor.cursor(), FileOffset::new(0x10));
        assert!(editor.reference_list().is_some());
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(
            editor
                .prepare_extension_command(&revision, Some(range(0x10, 2)), mark)
                .unwrap(),
            [Command::SelectFileBlock(range(0x10, 2))]
        );

        // A command without a range leaves the cursor alone, or goes to the
        // range that the row has.
        let plain = |name| RowCommand::parse(name).unwrap();
        let history = Command::FileNavigation(FileNavigation::History);
        for (at, name, expected) in [
            (None, "file.history", vec![history]),
            (
                Some(range(0x10, 2)),
                "block.select-all",
                vec![
                    Command::GotoFileTarget(FileOffset::new(0x10)),
                    Command::SelectWholeBlock,
                ],
            ),
        ] {
            let commands = editor.prepare_extension_command(&revision, at, plain(name));
            assert_eq!(commands.unwrap(), expected, "{name}");
        }
        for (at, command) in [
            (None, mark),
            (Some(range(0x3f, 2)), plain("tools.calculator")),
            // There is no block yet.
            (None, plain("block.resize")),
            (None, plain("block.export")),
        ] {
            let prepared = editor.prepare_extension_command(&revision, at, command);
            assert!(prepared.is_err(), "{command:?}");
        }
        editor.dispatch(Command::SelectWholeBlock).unwrap();
        let resize = plain("block.resize");
        assert!(
            editor
                .prepare_extension_command(&revision, None, resize)
                .is_ok()
        );
        editor.dispatch(Command::ClearBlock).unwrap();

        // An edit in progress and a changed document refuse every command.
        editor.dispatch(Command::BeginEdit).unwrap();
        assert!(matches!(
            editor.prepare_extension_command(&revision, Some(range(0x10, 2)), hex),
            Err(Error::EditingInProgress)
        ));
        editor.dispatch(Command::WriteByte(0x11)).unwrap();
        editor.dispatch(Command::DiscardEdit).unwrap();
        for command in [hex, mark, RowCommand::References] {
            let error = editor
                .prepare_extension_command(&revision, Some(range(0x10, 2)), command)
                .unwrap_err();
            assert!(error.to_string().contains("changed after"), "{error}");
        }
    }

    #[test]
    fn shared_extensions_keep_navigation_and_apply_one_reversible_overwrite() {
        let original = [0x10, 0x12, 0x90, 0xff, 0xaa];
        let mut editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
        assert_eq!(
            editor.dispatch(Command::OpenExtensions).unwrap(),
            Effect::OpenExtensions
        );
        editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        assert!(
            editor
                .dispatch(Command::RunExtension(Operation::InvertBlock))
                .is_err()
        );
        editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(4))).unwrap();

        editor
            .dispatch(Command::RunExtension(Operation::FirstBlockByte))
            .unwrap();
        assert_eq!(editor.cursor().get(), 1);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor().get(), 4);
        assert!(!editor.document().is_dirty());

        let invert = Command::RunExtension(Operation::InvertBlock);
        editor.dispatch(invert).unwrap();
        assert!(editor.is_editing());
        assert_eq!(editor.cursor().get(), 4);
        let mut bytes = [0; 5];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x10, 0xed, 0x6f, 0x00, 0xaa]);
        assert!(matches!(
            editor.dispatch(invert),
            Err(Error::EditingInProgress)
        ));
        editor.dispatch(Command::Undo).unwrap();
        assert!(!editor.document().is_dirty());
        editor.dispatch(Command::Redo).unwrap();
        assert!(editor.document().is_dirty());
        editor.dispatch(Command::DiscardEdit).unwrap();
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, original);
    }

    #[test]
    fn denied_and_over_limit_extension_edits_preserve_generation_and_edit_state() {
        for read_only in [true, false] {
            let len = MAX_EXTENSION_BYTES + 1;
            let mut editor =
                Editor::new(Document::new(MemorySource::new(vec![0x21; len])), read_only);
            editor.dispatch(Command::SelectWholeBlock).unwrap();
            let old_generation = editor.document().generation();
            let old_selection = editor.block_selection();
            let error = editor
                .dispatch(Command::RunExtension(Operation::InvertBlock))
                .unwrap_err();
            if read_only {
                assert!(matches!(error, Error::ReadOnly));
            } else {
                assert!(matches!(
                    error,
                    Error::LimitExceeded {
                        resource: "extension block",
                        ..
                    }
                ));
            }
            assert_eq!(editor.document().generation(), old_generation);
            assert_eq!(editor.block_selection(), old_selection);
            assert_eq!(editor.cursor().get(), 0);
            assert!(!editor.document().is_dirty());
            assert!(!editor.is_editing());
        }
    }

    #[test]
    fn a_command_without_values_takes_the_defaults_of_the_manifest() {
        let manifest = |arguments: &str, taken: &str| {
            let text = analysis(&[])
                + arguments
                + &format!(
                    "command=run:{taken}:Run:Run it\nplacement=run:index\napplies=run:document\n"
                );
            let Descriptor::Analysis(manifest) = Descriptor::parse(&text).unwrap() else {
                panic!("expected an analysis manifest");
            };
            let command = manifest.integration.as_ref().unwrap().commands[0].clone();
            manifest.values_without_form(&command)
        };
        assert_eq!(manifest("", "-"), Some(Vec::new()));
        let optional = "argument=query:text:Query:all\nargument=map:file:Map:optional\n";
        assert_eq!(
            manifest(optional, "-"),
            Some(vec![b"all".to_vec(), Vec::new()])
        );
        assert_eq!(manifest(optional, "query"), None);
        // The user has to name this file, so the form opens.
        assert_eq!(manifest("argument=map:file:Map:\n", "-"), None);
    }

    #[test]
    fn arguments_turn_entered_text_into_bytes() {
        let lines = "argument=key:hex:Key bytes:DE ad\nargument=count:number:Count:10\n\
                     argument=note:text:Note:a:b\n";
        let Descriptor::Analysis(manifest) =
            Descriptor::parse(&(analysis(&[]) + lines + "capability=edit\n")).unwrap()
        else {
            panic!("expected an analysis manifest");
        };
        assert!(manifest.edits.is_some());
        assert_eq!(manifest.default_arguments(), ["DE ad", "10", "a:b"]);
        let values = |texts: [&str; 3]| {
            manifest.argument_values(&texts.map(String::from), &mut |_, _, _| unreachable!())
        };
        assert_eq!(
            values(["DE ad", "10", "a:b"]).unwrap(),
            [
                vec![0xde, 0xad],
                16_u64.to_le_bytes().to_vec(),
                b"a:b".to_vec()
            ]
        );
        assert_eq!(
            values(["0011", "10t", ""]).unwrap(),
            [vec![0, 0x11], 10_u64.to_le_bytes().to_vec(), Vec::new()]
        );
        let long = "x".repeat(MAX_ARGUMENT_BYTES + 1);
        for (texts, index, message) in [
            (["", "1", ""], 0, "Key bytes: enter pairs"),
            (["D E A", "1", ""], 0, "Key bytes: enter pairs"),
            (["+1", "1", ""], 0, "Key bytes: enter pairs"),
            (["00", "", ""], 1, "Count: enter hex, or decimal with t"),
            (["00", "1FFFFFFFFFFFFFFFF", ""], 1, "Count: enter"),
            (["00", "1", "a\tb"], 2, "Note: has a control"),
            (["00", "1", &long], 2, "Note: longer than 256"),
        ] {
            let (at, error) = values(texts).unwrap_err();
            assert_eq!(at, index);
            assert!(error.starts_with(message), "{error}");
        }
        assert!(
            manifest
                .argument_values(&[], &mut |_, _, _| unreachable!())
                .is_err()
        );

        // The first text of a choice is the default, and no other text passes.
        let choice = |list: &str| {
            Descriptor::parse(&format!(
                "{}argument=sum:choice:Sum:{list}\n",
                analysis(&[])
            ))
        };
        let Descriptor::Analysis(with_choice) = choice("CRC-32|a:b = c|x").unwrap() else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(with_choice.default_arguments(), ["CRC-32"]);
        assert_eq!(with_choice.arguments[0].choices, ["CRC-32", "a:b = c", "x"]);
        let value =
            |text: &str| with_choice.argument_values(&[text.into()], &mut |_, _, _| unreachable!());
        assert_eq!(value("a:b = c").unwrap(), [b"a:b = c"]);
        for text in ["", "crc-32", "X", "CRC-32|x"] {
            assert_eq!(
                value(text).unwrap_err(),
                (0, "Sum: choose CRC-32, a:b = c, x".into())
            );
        }
        let list = |count: usize| {
            let texts: Vec<_> = (0..count).map(|index| index.to_string()).collect();
            texts.join("|")
        };
        assert!(choice(&list(MAX_CHOICES)).is_ok());
        assert!(choice(&format!("a|{}", "x".repeat(MAX_CHOICE_BYTES))).is_ok());
        for bad in [
            "",
            "one",
            "one|",
            "|one",
            "one||two",
            "one|one",
            "one| two",
            "one|\u{3b2}",
            &format!("a|{}", "x".repeat(MAX_CHOICE_BYTES + 1)),
            &list(MAX_CHOICES + 1),
        ] {
            assert!(choice(bad).is_err(), "{bad}");
        }

        // Four fit, five do not.
        let many = |count: usize| {
            let lines: String = (0..count)
                .map(|index| format!("argument=a{index}:text:A:\n"))
                .collect();
            Descriptor::parse(&(analysis(&[]) + &lines))
        };
        // A file has no default: only the user names one.
        let parse = |line: &str| Descriptor::parse(&(analysis(&[]) + line));
        assert!(parse("argument=list:file:List:/etc/hosts\n").is_err());
        let Descriptor::Analysis(with_file) =
            parse("argument=list:file:List:\nargument=low:number:Low:0\n").unwrap()
        else {
            panic!("expected an analysis manifest");
        };
        let values = |path: &str, len: usize| {
            with_file.argument_values(&[path.into(), "1".into()], &mut |index, name, limit| {
                assert_eq!((index, name, limit), (0, "a:b", MAX_ARGUMENT_FILE_BYTES));
                if len == 0 {
                    return Err("no such file".into());
                }
                Ok(vec![7; len])
            })
        };
        assert_eq!(values("a:b", 2).unwrap()[0], [7, 7]);
        assert!(values("a:b", MAX_ARGUMENT_FILE_BYTES).is_ok());
        for (path, len, message) in [
            ("", 1, "List: choose a file"),
            ("a:b", 0, "List: no such file"),
            (
                "a:b",
                MAX_ARGUMENT_FILE_BYTES + 1,
                "List: the file has more than 1 MiB",
            ),
        ] {
            assert_eq!(values(path, len), Err((0, message.to_owned())));
        }

        // One that the manifest calls optional can stay out.
        let Descriptor::Analysis(optional) = parse("argument=list:file:List:optional\n").unwrap()
        else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(optional.default_arguments(), [""]);
        let mut read = |_: usize, _: &str, _: usize| Ok(vec![7]);
        assert_eq!(
            optional.argument_values(&[String::new()], &mut read),
            Ok(vec![Vec::new()])
        );
        assert_eq!(
            optional.argument_values(&["a".into()], &mut read),
            Ok(vec![vec![7]])
        );

        // A larger one needs a module that reads it in parts.
        assert!(parse("argument=other:large-file:Other:/etc/hosts\n").is_err());
        let Descriptor::Analysis(with_large) = parse("argument=other:large-file:Other:\n").unwrap()
        else {
            panic!("expected an analysis manifest");
        };
        let large = |len: usize| {
            with_large.argument_values(&["big".into()], &mut |_, _, limit| {
                assert_eq!(limit, MAX_LARGE_FILE_BYTES);
                Ok(vec![0; len])
            })
        };
        assert!(large(MAX_LARGE_FILE_BYTES).is_ok());
        assert_eq!(
            large(MAX_LARGE_FILE_BYTES + 1),
            Err((0, "Other: the file has more than 64 MiB".into()))
        );

        assert!(many(MAX_ARGUMENTS).is_ok());

        let parse = |text: &str| match Descriptor::parse(text) {
            Ok(Descriptor::Analysis(manifest)) => Ok(manifest),
            Ok(_) => panic!("expected an analysis manifest"),
            Err(error) => Err(error.to_string()),
        };
        let request = analysis(&[("input", "request")]);
        let service = |name: &str, version| Service {
            name: name.into(),
            version,
        };
        let provider = parse(&(request.clone() + "provides=base64:2\n")).unwrap();
        assert_eq!(provider.provides, Some(service("base64", 2)));
        assert_eq!(provider.provides.unwrap().to_string(), "base64 2");
        let client = parse(&(analysis(&[]) + "uses=base64:1\nuses=crc:65535\n")).unwrap();
        assert_eq!(client.uses, [service("base64", 1), service("crc", 65535)]);
        assert_eq!(client.traits(), " · uses a service");
        let mut catalog = Catalog::default();
        let client_contract = client.clone();
        catalog.register_analysis(client.clone()).unwrap();
        assert_eq!(
            catalog.missing_dependency(&client_contract),
            client_contract.uses.first()
        );
        let base64_provider = analysis(&[
            ("id", "base64-provider"),
            ("name", "Base64 provider"),
            ("input", "request"),
        ]);
        catalog
            .register_analysis(parse(&(base64_provider + "provides=base64:1\n")).unwrap())
            .unwrap();
        assert_eq!(
            catalog.missing_dependency(&client_contract),
            client_contract.uses.get(1)
        );
        let crc_provider = analysis(&[
            ("id", "crc-provider"),
            ("name", "CRC provider"),
            ("input", "request"),
        ]);
        catalog
            .register_analysis(parse(&(crc_provider + "provides=crc:65535\n")).unwrap())
            .unwrap();
        assert!(catalog.dependencies_ready(&client_contract));
        for invalid in [
            request.clone(),
            request.clone() + "provides=base64\n",
            request.clone() + "provides=base64:0\n",
            request.clone() + "provides=base64:+1\n",
            request.clone() + "provides=base64:65536\n",
            request.clone() + "provides=Base 64:1\n",
            request.clone() + "provides=base64:1\nprovides=crc:1\n",
            request.clone() + "provides=base64:1\nstorage=private\n",
            request + "uses=base64:1\n",
            analysis(&[]) + "provides=base64:1\n",
            analysis(&[]) + "uses=base64:1\nuses=base64:2\n",
            analysis(&[]) + "uses=a:1\nuses=b:1\nuses=c:1\nuses=d:1\nuses=e:1\n",
            analysis(&[]) + "uses=base64:1\nrun=long\n",
            analysis(&[]) + "uses=base64:1\ncapability=edit\n",
        ] {
            assert!(parse(&invalid).is_err(), "{invalid}");
        }
        assert!(many(MAX_ARGUMENTS + 1).is_err());
    }
}
