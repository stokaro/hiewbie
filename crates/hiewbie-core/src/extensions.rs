//! Bounded extension manifests. Version 1 selects a built-in operation that
//! executes through Editor. Version 2 names a WebAssembly analysis module
//! that a frontend loads, verifies against the manifest hash, and runs on a
//! copy of a byte range. A module with an edit capability may propose changes;
//! they reach the document only through
//! [`crate::Editor::apply_extension_edit`] after the user confirms them.

mod grants;

use sha2::{Digest, Sha256};

use crate::annotations::AnnotationDialog;
use crate::formats::FileRange;
use crate::patch::hex;
use crate::{
    BookmarkCommand, ByteSource, Command, Document, DocumentRevision, Error, FileNavigation,
    FileOffset, LiteralReplacement, ViewControl, ViewMode,
};

pub use grants::{Decision, Grants, MAX_DECISIONS, Permission, SavedDecision, SavedProgram};

pub const MAX_MANIFEST_BYTES: usize = 4096;
pub const MAX_EXTENSION_BYTES: usize = 64 * 1024;
pub const MAX_LOCAL_EXTENSIONS: usize = 16;

/// A command a module attaches to a row of its view. The host runs it once,
/// after the user accepts the row and the view closes. Only these commands are
/// accepted: none changes the document or writes a file without the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowCommand {
    View(ViewMode),
    MarkBlock,
    References,
    /// Works without the range of the row. The cursor goes to it first, if the
    /// row has one.
    Plain(&'static PlainCommand),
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
    format!("the file has more than {} MiB", limit / (1024 * 1024))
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
}

impl Argument {
    /// Read `<id>:<kind>:<label>:<default>`. The default may contain colons.
    /// For a choice it is the list of texts, with `|` between them.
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
        let argument = Self {
            id: id.into(),
            kind,
            label: label.into(),
            default: default.into(),
            choices,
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

/// A version 2 manifest for a WebAssembly analysis module. Analysis reads
/// the selected bytes or the open document only, so it needs no permission.
/// Proposing edits needs the declared edit capability and the user's consent
/// for each proposal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// A file name in the manifest's own directory.
    pub module: String,
    pub sha256: [u8; 32],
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
    pub bytes: Vec<u8>,
}

/// Signatures in one manifest.
pub const MAX_SIGNATURES: usize = 4;
/// Bytes of one signature.
pub const MAX_SIGNATURE_BYTES: usize = 16;

impl Signature {
    /// Read `offset:bytes`, both hexadecimal.
    fn parse(text: &str) -> Option<Self> {
        let (offset, digits) = text.split_once(':')?;
        let hexadecimal =
            |text: &str| !text.is_empty() && text.bytes().all(|digit| digit.is_ascii_hexdigit());
        if !hexadecimal(offset)
            || !hexadecimal(digits)
            || digits.len() % 2 != 0
            || digits.len() > 2 * MAX_SIGNATURE_BYTES
        {
            return None;
        }
        Some(Self {
            offset: FileOffset::new(u64::from_str_radix(offset, 16).ok()?),
            bytes: (0..digits.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&digits[at..at + 2], 16))
                .collect::<Result<_, _>>()
                .ok()?,
        })
    }

    /// Whether the document, with pending edits, has these bytes there. A
    /// range that cannot be read does not match.
    fn matches<S: ByteSource>(&self, document: &mut Document<S>) -> bool {
        let mut found = [0; MAX_SIGNATURE_BYTES];
        let found = &mut found[..self.bytes.len()];
        document
            .read_at(self.offset, found)
            .is_ok_and(|read| read == found.len())
            && *found == *self.bytes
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

    /// What a run does besides analyzing, for the catalog: ` · ` and a list,
    /// or nothing.
    #[must_use]
    pub fn traits(&self) -> String {
        let traits: Vec<&str> = [
            (!self.formats.is_empty(), "opens with F8"),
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

    /// The module hash as a manifest writes it.
    pub fn sha256_text(&self) -> String {
        hex(&self.sha256)
    }

    /// Check that the module bytes are the ones the manifest names.
    pub fn verify(&self, module: &[u8]) -> Result<(), Error> {
        if Sha256::digest(module).as_slice() == self.sha256 {
            Ok(())
        } else {
            Err(Error::Analysis(
                "Module does not match the manifest SHA-256".into(),
            ))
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

    /// Parse a version 1 or version 2 manifest.
    pub fn parse(input: &str) -> Result<Self, Error> {
        if input.len() > MAX_MANIFEST_BYTES {
            return Err(Error::LimitExceeded {
                resource: "extension manifest",
                limit: MAX_MANIFEST_BYTES,
            });
        }
        if input.lines().next() == Some("hiewbie-extension 2") {
            return parse_analysis(input).map(Box::new).map(Self::Analysis);
        }
        parse_data(input)
    }
}

fn manifest_error(message: &str) -> Error {
    Error::Analysis(format!("Extension manifest: {message}"))
}

/// The optional lines of an analysis manifest after `input=`, in their order.
const OPTIONAL_LINES: [&str; 15] = [
    "provides",
    "format",
    "reads",
    "storage",
    "output",
    "run",
    "uses",
    "argument",
    "http",
    "link",
    "program",
    "key",
    "asks",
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
    let module = field(&mut lines, "module")
        .filter(|module| {
            module.len() <= 64
                && module.len() > ".wasm".len()
                && module.ends_with(".wasm")
                && !module.starts_with('.')
                && module
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
        .ok_or_else(|| manifest_error("expected a .wasm file name in the manifest directory"))?;
    let sha256 = field(&mut lines, "sha256")
        .and_then(parse_digest)
        .ok_or_else(|| manifest_error("expected a lowercase hexadecimal SHA-256"))?;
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
            manifest_error("expected format=offset:bytes with up to 16 hexadecimal bytes")
        })?);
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
        Some("capability=edit") if input == Input::Document => {
            return Err(manifest_error(
                "capability=edit needs input=block or input=window",
            ));
        }
        Some("capability=edit" | "capability=resize") if output.is_some() => {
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
    if !formats.is_empty() && (edits.is_some() || !arguments.is_empty() || asks) {
        return Err(manifest_error(
            "a module that opens a format cannot ask for values or do what the user decides about",
        ));
    }
    Ok(AnalysisManifest {
        id: id.into(),
        name: name.into(),
        version: version.into(),
        module: module.into(),
        sha256,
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
        help,
    })
}

/// What a module wants to change, before the host checks it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Edited {
    /// The whole input, as long as before, with other bytes in it.
    Input(Vec<u8>),
    /// Ranges and the bytes to put there, relative to the start of the input,
    /// in order and apart.
    Ranges(Vec<LiteralReplacement>),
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

/// Parse a version 1 manifest, which has no module. Only printable ASCII
/// labels are accepted.
fn parse_data(input: &str) -> Result<Descriptor, Error> {
    let mut lines = input.lines();
    let invalid = manifest_error;
    match lines.next() {
        Some("hiewbie-extension 1") => {}
        Some(line) if line.starts_with("hiewbie-extension ") => {
            return Err(invalid("unsupported version"));
        }
        _ => return Err(invalid("missing header")),
    }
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
    let operation = match lines.next() {
        Some("operation=first-block-byte") => Operation::FirstBlockByte,
        Some("operation=invert-block") => Operation::InvertBlock,
        Some("operation=key-map") => {
            return KeyMap::parse(id, name, lines).map(Descriptor::Keys);
        }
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
#[derive(Default)]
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

impl Catalog {
    pub fn len(&self) -> usize {
        BUNDLED.len() + self.local.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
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

    /// The first module whose manifest has a signature that matches.
    pub fn format_reader<S: ByteSource>(&self, document: &mut Document<S>) -> Option<usize> {
        self.local
            .iter()
            .position(|entry| match entry {
                Descriptor::Analysis(manifest) => manifest
                    .formats
                    .iter()
                    .any(|signature| signature.matches(document)),
                Descriptor::Operation(_) | Descriptor::Keys(_) => false,
            })
            .map(|index| BUNDLED.len() + index)
    }

    /// Register a version 1 manifest.
    pub fn register(&mut self, input: &str) -> Result<usize, Error> {
        match Descriptor::parse(input)? {
            Descriptor::Analysis(_) => Err(Error::Analysis(
                "Analysis extensions are loaded with their module".into(),
            )),
            descriptor => self.add(descriptor),
        }
    }

    /// Register an analysis manifest whose module the frontend has verified
    /// and loaded.
    pub fn register_analysis(&mut self, manifest: Box<AnalysisManifest>) -> Result<usize, Error> {
        self.add(Descriptor::Analysis(manifest))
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

    #[test]
    fn every_row_command_has_the_name_it_parses_from() {
        let plain = PLAIN_COMMANDS.iter().map(RowCommand::Plain);
        for command in [
            RowCommand::View(ViewMode::Hex),
            RowCommand::View(ViewMode::Text),
            RowCommand::View(ViewMode::Code),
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
        format!("hiewbie-extension 1\nid={id}\nname=Fixture extension\noperation={operation}\n")
    }

    #[test]
    fn catalog_rejects_bad_versions_escapes_duplicate_ids_and_excess_entries() {
        let mut catalog = Catalog::default();
        let initial = catalog.len();
        for invalid in [
            module("has space", "invert-block"),
            module("bad-version", "invert-block").replacen(" 1", " 2", 1),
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

    const DIGEST: &str = "979924ec78e0e97aec8c3fffbe2c6cbd59720e32240c0387925473e63e967a05";

    fn analysis(lines: &[(&str, &str)]) -> String {
        let mut text = String::from("hiewbie-extension 2\n");
        for (key, value) in [
            ("id", "int3-runs"),
            ("name", "Int3 padding runs"),
            ("version", "1.0.0"),
            ("module", "int3-runs.wasm"),
            ("sha256", DIGEST),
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
    fn analysis_manifests_name_a_local_module_by_hash() {
        let Descriptor::Analysis(manifest) = Descriptor::parse(&analysis(&[])).unwrap() else {
            panic!("expected an analysis manifest");
        };
        assert_eq!(manifest.id, "int3-runs");
        assert_eq!(manifest.version, "1.0.0");
        assert_eq!(manifest.module, "int3-runs.wasm");
        assert_eq!(manifest.input, Input::Window);
        assert_eq!(manifest.sha256[0], 0x97);
        assert_eq!(manifest.edits, None);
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
        assert!(reader.storage);
        for signatures in [
            "format=0\n".to_owned(),
            "format=0:\n".into(),
            "format=:50\n".into(),
            "format=0:5\n".into(),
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
        assert!(manifest.verify(b"other bytes").is_err());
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
        let empty = Descriptor::parse(&analysis(&[(
            "sha256",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        )]));
        let Ok(Descriptor::Analysis(empty)) = empty else {
            panic!("expected an analysis manifest");
        };
        empty.verify(b"").unwrap();

        let upper = DIGEST.to_ascii_uppercase();
        let short = &DIGEST[1..];
        for invalid in [
            analysis(&[("id", "Upper")]),
            analysis(&[("name", "")]),
            analysis(&[("version", "1.0.")]),
            analysis(&[("version", "v1")]),
            analysis(&[("module", "../escape.wasm")]),
            analysis(&[("module", "nested/module.wasm")]),
            analysis(&[("module", ".wasm")]),
            analysis(&[("module", "module.bin")]),
            analysis(&[("sha256", &upper)]),
            analysis(&[("sha256", short)]),
            analysis(&[("input", "file")]),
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
            .register("hiewbie-extension 1\nid=one\nname=One\noperation=invert-block\n")
            .unwrap();
        catalog
            .register("hiewbie-extension 1\nid=two\nname=Two\noperation=invert-block\n")
            .unwrap();
        assert_eq!(catalog.id(0), Some("first-block-byte"));
        assert_eq!(catalog.id(first), Some("one"));
        assert!(catalog.unload(0).is_err());
        assert_eq!(catalog.unload(first).unwrap().id(), "one");
        assert_eq!(catalog.id(first), Some("two"));
        assert!(catalog.unload(first + 1).is_err());
        // An unloaded id can be registered again.
        catalog
            .register("hiewbie-extension 1\nid=one\nname=One\noperation=invert-block\n")
            .unwrap();
        assert_eq!(catalog.len(), BUNDLED.len() + 2);
    }

    const RUSSIAN: &str = include_str!("../../../examples/key-maps/russian-keys.hxe");
    const BOXES: &str = include_str!("../../../examples/key-maps/box-drawing.hxe");

    #[test]
    fn one_key_map_at_a_time_changes_what_a_key_types() {
        let mut catalog = Catalog::default();
        assert_eq!(catalog.toggle_keys(0), None);
        let russian = catalog.register(RUSSIAN).unwrap();
        let boxes = catalog.register(BOXES).unwrap();
        catalog
            .register(include_str!(
                "../../../examples/key-maps/ukrainian-keys.hxe"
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
                "hiewbie-extension 1\nid=keys\nname=Keys\noperation=key-map\n{lines}"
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
