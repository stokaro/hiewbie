//! Versioned descriptions and argument decoding for stable semantic commands.

use std::fmt;
use std::num::{NonZeroU8, NonZeroU16};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{
    AssemblyPadding, AssemblyReplay, BlockBoundary, BlockPattern, BlockPlacement, BlockTransfer,
    BookmarkCommand, BookmarkViewport, ByteSource, Command, CursorOffsetMenu, CursorOffsetTarget,
    DecodeMode, DisplayBaseRequest, DosAddress, Editor, Effect, EncodedCharacter, Endian, Error,
    FileNavigation, FileOffset, FileRange, HeaderFieldTarget, IntegerEditor, IntegerTarget,
    IntegerWidth, Operation, RowKey, SearchSeed, StructureRef, ViewControl, ViewMode,
    VirtualAddress,
};
use crate::MAX_BLOCK_PATTERN_BYTES;
use crate::annotations::{
    AnnotationDialog, AnnotationDomain, AnnotationText, MarkColor, SavedColor, TextAnnotation,
};

impl Argument for AnnotationText {
    const KIND: &'static str = "annotation-text";

    fn decode(value: &Value) -> Option<Self> {
        Self::new(value.as_str()?)
    }

    fn encode(self) -> Value {
        self.as_str().into()
    }
}
use crate::ReferenceScope;
use crate::instructions::{ArmRevision, CpuProfile};

/// The contract version of the machine-readable command catalog.
pub const COMMAND_SCHEMA_VERSION: u32 = 1;

/// Where the application completes the operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandExecution {
    /// Runs in the shared editor, possibly starting a bounded background operation.
    Editor,
    /// Requests platform work or a presentation owned by the caller.
    Frontend,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ArgumentInfo {
    pub name: &'static str,
    pub kind: &'static str,
    pub required: bool,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub choices: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CommandInfo {
    pub id: &'static str,
    /// What the command does, in the words of the user.
    pub name: &'static str,
    /// Other words for the task, in lower case.
    pub terms: &'static [&'static str],
    pub description: &'static str,
    pub execution: CommandExecution,
    pub arguments: &'static [ArgumentInfo],
}

/// A frontend-independent command invocation suitable for serialization.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequest {
    pub id: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub arguments: Map<String, Value>,
}

impl CommandRequest {
    pub fn resolve(&self) -> Result<Command, CommandRequestError> {
        resolve_command(&self.id, &self.arguments)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandRequestError {
    UnknownCommand,
    UnexpectedArgument(String),
    MissingArgument(&'static str),
    InvalidArgument {
        name: &'static str,
        kind: &'static str,
    },
}

impl fmt::Display for CommandRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand => f.write_str("unknown command ID"),
            Self::UnexpectedArgument(name) => write!(f, "unexpected command argument {name:?}"),
            Self::MissingArgument(name) => write!(f, "missing command argument {name}"),
            Self::InvalidArgument { name, kind } => {
                write!(f, "invalid command argument {name}; expected {kind}")
            }
        }
    }
}

impl std::error::Error for CommandRequestError {}

#[derive(Debug)]
pub enum NamedCommandError {
    Request(CommandRequestError),
    Execution(Error),
}

impl fmt::Display for NamedCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Request(error) => error.fmt(f),
            Self::Execution(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for NamedCommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Request(error) => Some(error),
            Self::Execution(error) => Some(error),
        }
    }
}

trait Argument: Sized {
    const KIND: &'static str;
    const REQUIRED: bool = true;
    const CHOICES: &'static [&'static str] = &[];

    fn decode(value: &Value) -> Option<Self>;
    fn encode(self) -> Value;
}

const fn argument<A: Argument>(name: &'static str) -> ArgumentInfo {
    ArgumentInfo {
        name,
        kind: A::KIND,
        required: A::REQUIRED,
        choices: A::CHOICES,
    }
}

fn read<A: Argument>(
    name: &'static str,
    arguments: &Map<String, Value>,
) -> Result<A, CommandRequestError> {
    let value = match arguments.get(name) {
        Some(value) => value,
        None if !A::REQUIRED => &Value::Null,
        None => return Err(CommandRequestError::MissingArgument(name)),
    };
    A::decode(value).ok_or(CommandRequestError::InvalidArgument {
        name,
        kind: A::KIND,
    })
}

fn integer(value: &Value) -> Option<i128> {
    // Read unsigned before signed so u64::MAX survives decoding.
    if let Some(value) = value.as_u64() {
        return Some(value.into());
    }
    if let Some(value) = value.as_i64() {
        return Some(value.into());
    }
    let text = value.as_str()?;
    if let Some(hex) = text.strip_prefix("0x") {
        i128::from_str_radix(hex, 16).ok()
    } else if let Some(hex) = text.strip_prefix("-0x") {
        i128::from_str_radix(hex, 16).ok()?.checked_neg()
    } else {
        text.parse().ok()
    }
}

macro_rules! integer_argument {
    ($($type:ty => $kind:literal),+ $(,)?) => {$(
        impl Argument for $type {
            const KIND: &'static str = $kind;

            fn decode(value: &Value) -> Option<Self> {
                Self::try_from(integer(value)?).ok()
            }

            fn encode(self) -> Value {
                // Strings preserve the full integer range in JavaScript consumers.
                Value::String(self.to_string())
            }
        }
    )+};
}

integer_argument!(
    u8 => "u8",
    u16 => "u16",
    u64 => "u64",
    i32 => "i32",
    i64 => "i64",
    usize => "index",
);

impl Argument for NonZeroU8 {
    const KIND: &'static str = "nonzero-u8";

    fn decode(value: &Value) -> Option<Self> {
        Self::new(u8::decode(value)?)
    }

    fn encode(self) -> Value {
        self.get().encode()
    }
}

impl Argument for NonZeroU16 {
    const KIND: &'static str = "nonzero-u16";

    fn decode(value: &Value) -> Option<Self> {
        Self::new(u16::decode(value)?)
    }

    fn encode(self) -> Value {
        self.get().encode()
    }
}

impl Argument for bool {
    const KIND: &'static str = "boolean";

    fn decode(value: &Value) -> Option<Self> {
        value.as_bool()
    }

    fn encode(self) -> Value {
        Value::Bool(self)
    }
}

impl<A: Argument> Argument for Option<A> {
    const KIND: &'static str = A::KIND;
    const REQUIRED: bool = false;
    const CHOICES: &'static [&'static str] = A::CHOICES;

    fn decode(value: &Value) -> Option<Self> {
        if value.is_null() {
            Some(None)
        } else {
            A::decode(value).map(Some)
        }
    }

    fn encode(self) -> Value {
        self.map_or(Value::Null, Argument::encode)
    }
}

impl Argument for FileOffset {
    const KIND: &'static str = "file-offset";

    fn decode(value: &Value) -> Option<Self> {
        u64::decode(value).map(Self::new)
    }

    fn encode(self) -> Value {
        self.get().encode()
    }
}

impl Argument for VirtualAddress {
    const KIND: &'static str = "virtual-address";

    fn decode(value: &Value) -> Option<Self> {
        u64::decode(value).map(Self::new)
    }

    fn encode(self) -> Value {
        self.get().encode()
    }
}

impl Argument for CursorOffsetTarget {
    const KIND: &'static str = "cursor-offset-target";

    fn decode(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        if fields.len() != 2 {
            return None;
        }
        let width = IntegerWidth::decode(fields.get("width")?)?;
        if let Some(mode) = fields.get("mode") {
            return Some(Self::Absolute {
                width,
                mode: ViewMode::decode(mode)?,
            });
        }
        Some(Self::Relative {
            width,
            order: Endian::decode(fields.get("order")?)?,
        })
    }

    fn encode(self) -> Value {
        let (width, field, value) = match self {
            Self::Absolute { width, mode } => (width, "mode", mode.encode()),
            Self::Relative { width, order } => (width, "order", order.encode()),
        };
        Value::Object(
            [
                ("width".to_owned(), width.encode()),
                (field.to_owned(), value),
            ]
            .into_iter()
            .collect(),
        )
    }
}

impl Argument for BlockPattern {
    const KIND: &'static str = "byte-pattern";

    fn decode(value: &Value) -> Option<Self> {
        let items = value.as_array()?;
        if items.len() > MAX_BLOCK_PATTERN_BYTES {
            return None;
        }
        let mut bytes = [0; MAX_BLOCK_PATTERN_BYTES];
        for (dst, src) in bytes.iter_mut().zip(items) {
            *dst = u8::decode(src)?;
        }
        Self::new(&bytes[..items.len()]).ok()
    }

    fn encode(self) -> Value {
        Value::Array(self.bytes().iter().copied().map(Value::from).collect())
    }
}

impl Argument for EncodedCharacter {
    const KIND: &'static str = "encoded-character-bytes";

    fn decode(value: &Value) -> Option<Self> {
        let items = value.as_array()?;
        let mut bytes = [0; 4];
        let bytes = bytes.get_mut(..items.len())?;
        for (byte, value) in bytes.iter_mut().zip(items) {
            *byte = u8::decode(value)?;
        }
        Self::new(bytes)
    }

    fn encode(self) -> Value {
        Value::Array(self.bytes().iter().copied().map(Value::from).collect())
    }
}

impl Argument for AssemblyReplay {
    const KIND: &'static str = "reviewed-assembly-patch";

    fn decode(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        if fields.len() != 7 {
            return None;
        }
        let encoding = fields.get("encoding")?.as_array()?;
        let mut bytes = [0; crate::instructions::MAX_INSTRUCTION_BYTES];
        let bytes = bytes.get_mut(..encoding.len())?;
        for (byte, value) in bytes.iter_mut().zip(encoding) {
            *byte = u8::decode(value)?;
        }
        let digest = fields.get("original_sha256")?.as_array()?;
        let mut expected = [0; 32];
        if digest.len() != expected.len() {
            return None;
        }
        for (byte, value) in expected.iter_mut().zip(digest) {
            *byte = u8::decode(value)?;
        }
        Self::new(
            FileRange {
                offset: FileOffset::decode(fields.get("offset")?)?,
                len: u64::decode(fields.get("span")?)?,
            },
            VirtualAddress::decode(fields.get("address")?)?,
            DecodeMode::decode(fields.get("mode")?)?,
            bytes,
            AssemblyPadding::decode(fields.get("padding")?)?,
            expected,
        )
    }

    fn encode(self) -> Value {
        serde_json::json!({
            "offset": self.offset.encode(),
            "address": self.address.encode(),
            "span": u64::from(self.span).encode(),
            "mode": self.mode.encode(),
            "encoding": self.encoding(),
            "padding": self.padding.encode(),
            "original_sha256": self.expected,
        })
    }
}

impl Argument for DisplayBaseRequest {
    const KIND: &'static str = "display-base-expression";

    fn decode(value: &Value) -> Option<Self> {
        Self::parse(value.as_str()?).ok()
    }

    fn encode(self) -> Value {
        Value::String(match self {
            Self::Add(value) => format!("+0x{value:x}"),
            Self::Subtract(value) => format!("-0x{value:x}"),
            Self::CurrentAt(value) => format!("*0x{value:x}"),
        })
    }
}

macro_rules! choices {
    ($name:ty, $kind:literal, {$($text:literal => $value:path),+ $(,)?}) => {
        impl Argument for $name {
            const KIND: &'static str = $kind;
            const CHOICES: &'static [&'static str] = &[$($text),+];

            fn decode(value: &Value) -> Option<Self> {
                match value.as_str()? {
                    $($text => Some($value),)+
                    _ => None,
                }
            }

            fn encode(self) -> Value {
                Value::String(match self {
                    $($value => $text,)+
                }.to_owned())
            }
        }
    };
}

choices!(AnnotationDomain, "annotation-domain", {
    "file" => AnnotationDomain::File, "virtual" => AnnotationDomain::Virtual,
    "slice" => AnnotationDomain::Slice,
});
choices!(TextAnnotation, "annotation-kind", {
    "name" => TextAnnotation::Name, "comment" => TextAnnotation::Comment,
});
choices!(MarkColor, "mark-color", {
    "yellow" => MarkColor::Yellow, "cyan" => MarkColor::Cyan,
    "green" => MarkColor::Green, "magenta" => MarkColor::Magenta,
});

/// A named color, or a console attribute as two hexadecimal digits (`4F`).
impl Argument for SavedColor {
    const KIND: &'static str = "mark-color";
    const CHOICES: &'static [&'static str] = <MarkColor as Argument>::CHOICES;

    fn decode(value: &Value) -> Option<Self> {
        if let Some(color) = MarkColor::decode(value) {
            return Some(color.into());
        }
        let text = value.as_str()?;
        let digits = text.strip_prefix("0x").unwrap_or(text);
        (digits.len() == 2)
            .then(|| u8::from_str_radix(digits, 16).ok())
            .flatten()
            .map(SavedColor::from_attribute)
    }

    fn encode(self) -> Value {
        match self.canonical() {
            SavedColor::Named(color) => color.encode(),
            SavedColor::Attribute(attribute) => Value::String(format!("{attribute:02X}")),
        }
    }
}

choices!(ViewMode, "view-mode", {
    "text" => ViewMode::Text, "hex" => ViewMode::Hex, "code" => ViewMode::Code,
});
/// The listed names are the picker profiles. Any other valid AMD signature,
/// such as `amd-830f10` or `amd-f17-m31-s0`, is accepted as well.
impl Argument for CpuProfile {
    const KIND: &'static str = "cpu-profile";
    const CHOICES: &'static [&'static str] = &[
        "intel-x87",
        "intel-90672",
        "amd-x87",
        "amd-800f12",
        "x86-strict",
        "cortex-a9-r2p0",
        "cortex-a9-r3p0",
        "cortex-a53-r0p4",
        "cortex-a710-r2p0",
        "cortex-a710-r2p1",
    ];

    fn decode(value: &Value) -> Option<Self> {
        value.as_str()?.parse().ok()
    }

    fn encode(self) -> Value {
        Value::String(self.to_string())
    }
}
choices!(ArmRevision, "arm-revision", {
    "armv4t" => ArmRevision::V4T, "armv5t" => ArmRevision::V5T,
    "armv5te" => ArmRevision::V5TE, "armv5tej" => ArmRevision::V5TEJ,
    "armv6" => ArmRevision::V6, "armv6k" => ArmRevision::V6K,
    "armv6t2" => ArmRevision::V6T2, "armv7" => ArmRevision::V7,
    "armv8" => ArmRevision::V8,
});
/// The listed names are the built-in decoders. A loaded extension adds
/// `<plugin>.<decoder>` names, which the editor accepts only while it is loaded.
impl Argument for DecodeMode {
    const KIND: &'static str = "decode-mode";
    const CHOICES: &'static [&'static str] =
        &["x86-16", "x86-32", "x86-64", "arm", "thumb", "aarch64"];

    fn decode(value: &Value) -> Option<Self> {
        let text = value.as_str()?;
        if let Some(name) = crate::instructions::ContributedName::parse_architecture(text) {
            return Some(Self::Contributed(name));
        }
        Self::CHOICES
            .contains(&text)
            .then(|| text.parse().ok())
            .flatten()
    }

    fn encode(self) -> Value {
        Value::String(self.to_string())
    }
}
/// `auto` and `none` are listed. A loaded extension adds `<plugin>.<space>`
/// names, which the editor accepts only while it is loaded.
impl Argument for crate::address_map::MapChoice {
    const KIND: &'static str = "address-map";
    const CHOICES: &'static [&'static str] = &["auto", "none"];

    fn decode(value: &Value) -> Option<Self> {
        value.as_str()?.parse().ok()
    }

    fn encode(self) -> Value {
        Value::String(self.to_string())
    }
}
/// `auto` and `none` are listed. A loaded extension with a format view adds
/// its id, which the editor accepts only while it is loaded.
impl Argument for crate::format_view::ViewChoice {
    const KIND: &'static str = "format-view";
    const CHOICES: &'static [&'static str] = &["auto", "none"];

    fn decode(value: &Value) -> Option<Self> {
        value.as_str()?.parse().ok()
    }

    fn encode(self) -> Value {
        Value::String(self.to_string())
    }
}
impl Argument for crate::pixels::PixelChoice {
    const KIND: &'static str = "pixel-view";
    const CHOICES: &'static [&'static str] = &["auto", "none"];

    fn decode(value: &Value) -> Option<Self> {
        value.as_str()?.parse().ok()
    }

    fn encode(self) -> Value {
        Value::String(self.to_string())
    }
}
choices!(Endian, "endian", {"little" => Endian::Little, "big" => Endian::Big});
choices!(AssemblyPadding, "assembly-padding", {
    "preserve" => AssemblyPadding::Preserve, "nop" => AssemblyPadding::Nop,
});
choices!(ReferenceScope, "reference-scope", {
    "image" => ReferenceScope::Image, "selection" => ReferenceScope::Selection,
    "region" => ReferenceScope::Region
});
choices!(BlockBoundary, "block-boundary", {"first" => BlockBoundary::First, "last" => BlockBoundary::Last});
choices!(BlockPlacement, "block-placement", {
    "overwrite" => BlockPlacement::Overwrite, "insert" => BlockPlacement::Insert,
});
choices!(Operation, "extension-operation", {
    "first-block-byte" => Operation::FirstBlockByte, "invert-block" => Operation::InvertBlock,
});
choices!(IntegerEditor, "integer-editor", {
    "byte-bits" => IntegerEditor::ByteBits, "word-bits" => IntegerEditor::WordBits,
    "dword-bits" => IntegerEditor::DwordBits, "dword-value" => IntegerEditor::DwordValue,
    "qword-value" => IntegerEditor::QwordValue,
});
choices!(RowKey, "row-key", {
    "up" => RowKey::Up, "down" => RowKey::Down,
    "page-up" => RowKey::PageUp, "page-down" => RowKey::PageDown,
    "first-row" => RowKey::FirstRow, "last-row" => RowKey::LastRow,
});
choices!(IntegerWidth, "integer-width", {
    "byte" => IntegerWidth::Byte, "word" => IntegerWidth::Word,
    "dword" => IntegerWidth::Dword, "qword" => IntegerWidth::Qword,
});

macro_rules! command_catalog {
    ($($pattern:pat => $id:literal, $title:literal, [$($term:literal),*],
       $description:literal, $execution:ident,
       [$($name:ident: $type:ty => $value:expr),*] => $command:expr;)+) => {
        /// Stable semantic command catalog, independent of frontend shortcuts.
        pub const COMMANDS: &[CommandInfo] = &[$(
            CommandInfo {
                id: $id,
                name: $title,
                terms: &[$($term),*],
                description: $description,
                execution: CommandExecution::$execution,
                arguments: &[$(argument::<$type>(stringify!($name))),*],
            },
        )+];

        impl Command {
            /// Persistent command identity, independent of a frontend's physical keys.
            #[must_use]
            #[allow(unused_variables, reason = "The encoding arm uses the same pattern bindings")]
            pub const fn id(&self) -> &'static str {
                match self {$($pattern => $id,)+}
            }

            /// Encode canonical arguments using the same schema as command resolution.
            /// Returns None for typed values that violate the external schema.
            #[must_use]
            pub fn request(self) -> Option<CommandRequest> {
                let id = self.id();
                let arguments = match self {
                    $($pattern => [$((
                        stringify!($name).to_owned(),
                        <$type as Argument>::encode($value),
                    )),*].into_iter().collect(),)+
                };
                Some(CommandRequest { id: id.to_owned(), arguments })
            }
        }

        fn decode_command(
            id: &str,
            arguments: &Map<String, Value>,
        ) -> Result<Command, CommandRequestError> {
            match id {
                $($id => {
                    $(let $name = read::<$type>(stringify!($name), arguments)?;)*
                    Ok($command)
                },)+
                _ => Err(CommandRequestError::UnknownCommand),
            }
        }
    };
}

/// Find the schema entry for a stable command ID.
pub fn command_info(id: &str) -> Option<&'static CommandInfo> {
    COMMANDS.iter().find(|command| command.id == id)
}

/// Decode and validate a named request before any editor state changes.
pub fn resolve_command(
    id: &str,
    arguments: &Map<String, Value>,
) -> Result<Command, CommandRequestError> {
    let info = command_info(id).ok_or(CommandRequestError::UnknownCommand)?;
    if let Some(key) = arguments.keys().find(|key| {
        !info
            .arguments
            .iter()
            .any(|argument| argument.name == key.as_str())
    }) {
        return Err(CommandRequestError::UnexpectedArgument(key.clone()));
    }
    decode_command(id, arguments)
}

impl<S: ByteSource> Editor<S> {
    /// Dispatch a validated named request through the normal command handler.
    /// The caller owns the returned frontend effects, including persistence.
    pub fn dispatch_named(
        &mut self,
        id: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Effect, NamedCommandError> {
        let command = resolve_command(id, arguments).map_err(NamedCommandError::Request)?;
        self.dispatch(command).map_err(NamedCommandError::Execution)
    }
}

command_catalog! {
    Command::OpenAnnotations(AnnotationDialog::List) => "annotations.open", "Names and comments", ["annotations", "labels", "marks", "list names"],
        "List names, comments, and color ranges", Frontend,
        [] => Command::OpenAnnotations(AnnotationDialog::List);
    Command::OpenAnnotations(AnnotationDialog::Text(kind)) => "annotations.open-text", "Add a name or comment", ["annotate", "label", "rename"],
        "Enter a name or comment at the current position", Frontend,
        [kind: TextAnnotation => kind] => Command::OpenAnnotations(AnnotationDialog::Text(kind));
    Command::OpenAnnotations(AnnotationDialog::Color) => "annotations.open-color", "Color a byte range", ["highlight", "mark color"],
        "Choose a color for the current byte or block", Frontend,
        [] => Command::OpenAnnotations(AnnotationDialog::Color);
    Command::SetAnnotationText { kind, domain, text, id } => "annotations.set-text", "Set a name or comment", ["annotate", "label", "rename"],
        "Set an annotation at the cursor or edit one by ID", Editor,
        [kind: TextAnnotation => kind, domain: AnnotationDomain => domain, text: AnnotationText => text, id: Option<u64> => id] => Command::SetAnnotationText { kind, domain, text, id };
    Command::SetAnnotationColor(color) => "annotations.set-color", "Set a color", ["highlight", "mark color"],
        "Color the current byte or completed block", Editor,
        [color: SavedColor => color] => Command::SetAnnotationColor(color);
    Command::RemoveAnnotation(id) => "annotations.remove", "Remove an annotation", ["delete name", "delete comment", "delete color"],
        "Delete an annotation by ID", Editor,
        [id: u64 => id] => Command::RemoveAnnotation(id);
    Command::RetargetAnnotation(id) => "annotations.retarget", "Move an annotation here", ["reattach", "relocate"],
        "Reattach an annotation to the cursor or completed block", Editor,
        [id: u64 => id] => Command::RetargetAnnotation(id);
    Command::GotoAnnotation(id) => "annotations.goto", "Go to an annotation", ["jump to name", "jump to comment"],
        "Navigate to a resolved annotation", Editor,
        [id: u64 => id] => Command::GotoAnnotation(id);
    Command::NextColorMark => "annotations.next-color", "Go to next color mark", ["next highlight"],
        "Go to the next active color range, wrapping at EOF", Editor,
        [] => Command::NextColorMark;
    Command::OpenExtensions => "extensions.open", "Plugins and HEM modules", ["extensions", "plugin list", "run extension", "run plugin"],
        "Open the portable extension catalog", Frontend,
        [] => Command::OpenExtensions;
    Command::RunExtension(operation) => "extensions.run", "Run a built-in block operation", ["extension", "invert block"],
        "Run a validated portable extension operation", Editor,
        [operation: Operation => operation] => Command::RunExtension(operation);
    Command::GotoSymbol(index) => "navigate.symbol", "Go to a symbol", ["function", "jump to name", "export", "import"],
        "Follow a checked definition, import pointer slot, or PE forwarder string", Editor,
        [index: usize => index] => Command::GotoSymbol(index);
    Command::GotoSymbolRecord(index) => "navigate.symbol-record", "Go to the record of a symbol", ["symbol table entry"],
        "Follow the backing metadata record for a symbol", Editor,
        [index: usize => index] => Command::GotoSymbolRecord(index);
    Command::BeginEdit => "edit.begin", "Begin editing", ["edit mode", "modify", "change bytes", "patch"],
        "Begin a pending byte edit transaction", Editor,
        [] => Command::BeginEdit;
    Command::DiscardEdit => "edit.discard", "Discard changes", ["cancel edit", "revert", "throw away"],
        "Discard pending edits and leave edit mode", Editor,
        [] => Command::DiscardEdit;
    Command::WriteByte(byte) => "edit.write-byte", "Write a byte", ["change byte"],
        "Write a byte using the current input mode and advance", Editor,
        [byte: u8 => byte] => Command::WriteByte(byte);
    Command::AppendHexByte(byte) => "edit.append-hex-byte", "Append a byte", ["add byte", "grow file"],
        "Append one byte at Hex EOF and select the new byte", Editor,
        [byte: u8 => byte] => Command::AppendHexByte(byte);
    Command::WriteHexWord { odd, value } => "edit.write-hex-word", "Write a 16-bit character", ["unicode", "utf-16"],
        "Write one little-endian Hex character and advance", Editor,
        [odd: bool => odd, value: u16 => value] => Command::WriteHexWord { odd, value };
    Command::RestoreHexWord { odd, previous } => "edit.restore-hex-word", "Restore a 16-bit character", ["unicode", "utf-16"],
        "Restore the current or preceding Hex character", Editor,
        [odd: bool => odd, previous: bool => previous] => Command::RestoreHexWord { odd, previous };
    Command::XorPattern { pattern, high_digit } => "edit.xor-pattern", "XOR bytes with a pattern", ["encrypt", "decrypt"],
        "XOR the bytes at the cursor with one pattern and advance", Editor,
        [pattern: BlockPattern => pattern, high_digit: Option<u8> => high_digit] => Command::XorPattern { pattern, high_digit };
    Command::WriteCharacter { encoded, replaced } => "edit.write-character", "Write a character", ["type text"],
        "Stage one source-encoded character in Text edit", Editor,
        [encoded: EncodedCharacter => encoded, replaced: u8 => replaced] => Command::WriteCharacter { encoded, replaced };
    Command::ToggleInsert => "edit.toggle-insert", "Switch insert and overwrite", ["insertion mode", "overtype"],
        "Switch between overwrite and insertion in Text or Hex edit or block placement", Editor,
        [] => Command::ToggleInsert;
    Command::InsertFill { length, byte } => "edit.insert-fill", "Insert repeated bytes", ["add bytes", "grow file", "padding"],
        "Stage a run of bytes at the cursor", Editor,
        [length: u64 => length, byte: u8 => byte] => Command::InsertFill { length, byte };
    Command::DeleteBytes(length) => "edit.delete-bytes", "Delete bytes", ["remove bytes", "cut"],
        "Stage deletion of a checked byte range at the cursor", Editor,
        [length: u64 => length] => Command::DeleteBytes(length);
    Command::Truncate => "edit.truncate", "Cut the file at the cursor", ["truncate", "shorten", "set length"],
        "Stage a new file length equal to the cursor", Editor,
        [] => Command::Truncate;
    Command::DeleteBlock => "block.delete", "Delete selected block", ["remove selection", "cut"],
        "Stage deletion of the fixed block and enter edit mode", Editor,
        [] => Command::DeleteBlock;
    Command::TransferBlock { transfer: BlockTransfer::Copy, placement } => "block.copy", "Copy selected block", ["duplicate selection"],
        "Copy the fixed block to the cursor using explicit placement", Editor,
        [placement: BlockPlacement => placement] => Command::TransferBlock { transfer: BlockTransfer::Copy, placement };
    Command::TransferBlock { transfer: BlockTransfer::Move, placement } => "block.move", "Move selected block", ["relocate selection"],
        "Move the fixed block to the cursor using explicit placement", Editor,
        [placement: BlockPlacement => placement] => Command::TransferBlock { transfer: BlockTransfer::Move, placement };
    Command::OpenAssembly => "edit.open-assembly", "Assemble an instruction", ["assembler", "asm", "write code"],
        "Open the assembler at the current Code edit address", Frontend,
        [] => Command::OpenAssembly;
    Command::ReplayAssembly(patch) => "edit.replay-assembly", "Apply an assembled instruction", ["assembler", "asm"],
        "Apply an instruction encoding after checking the reviewed address, mode, and bytes", Editor,
        [patch: AssemblyReplay => patch] => Command::ReplayAssembly(patch);
    Command::NopInstruction => "edit.nop-instruction", "Replace instruction with NOPs", ["nop out", "disable code", "remove call"],
        "Replace the current instruction with architecture-appropriate NOPs", Editor,
        [] => Command::NopInstruction;
    Command::OpenIntegerEdit(editor) => "edit.open-integer", "Edit a numeric value", ["number", "bits", "dword", "qword", "integer"],
        "Read the selected numeric field and open its editor", Frontend,
        [editor: IntegerEditor => editor] => Command::OpenIntegerEdit(editor);
    Command::WriteInteger { target, value } => "edit.write-integer", "Write a number at an offset", ["dword", "qword", "integer"],
        "Overwrite a checked fixed-width integer as one edit", Editor,
        [offset: FileOffset => target.offset, width: IntegerWidth => target.width, order: Endian => target.order, value: u64 => value] => Command::WriteInteger { target: IntegerTarget { offset, width, order }, value };
    Command::PutInteger { width, order, value } => "edit.put-integer", "Write a number at the cursor", ["dword", "qword", "integer"],
        "Overwrite the fixed-width integer at the cursor as one edit and move behind it", Editor,
        [width: IntegerWidth => width, order: Endian => order, value: u64 => value] => Command::PutInteger { width, order, value };
    Command::WriteHeaderField { target, value } => "edit.write-header-field", "Write a header field", ["edit header"],
        "Apply a revision-bound parsed header value as one pending edit", Editor,
        [index: usize => target.index, offset: FileOffset => target.offset, width: IntegerWidth => target.width, order: Endian => target.order, expected: u64 => target.expected, generation: u64 => target.generation, value: u64 => value] => Command::WriteHeaderField { target: HeaderFieldTarget { index, offset, width, order, expected, generation }, value };
    Command::RestoreByte => "edit.restore-byte", "Restore the byte", ["original byte", "revert byte"],
        "Restore the source byte under the cursor without moving", Editor,
        [] => Command::RestoreByte;
    Command::RestoreFirstValue => "edit.restore-first-value", "Restore the first value of the byte", ["original value", "before all saves"],
        "Put the value from before all saved edits of the byte into the edit", Editor,
        [] => Command::RestoreFirstValue;
    Command::RestorePreviousByte => "edit.restore-previous-byte", "Restore the previous byte", ["original byte", "backspace"],
        "Restore the previous source byte and move back to it", Editor,
        [] => Command::RestorePreviousByte;
    Command::RestorePreviousByteWithHighDigit(digit) => "edit.restore-previous-byte-with-high-digit", "Restore previous byte, keep digit", ["backspace"],
        "Keep a high digit in Hex or Decode overwrite and restore the preceding source byte", Editor,
        [digit: u8 => digit] => Command::RestorePreviousByteWithHighDigit(digit);
    Command::Undo => "edit.undo", "Undo", ["step back", "revert last change"],
        "Undo one pending byte edit", Editor,
        [] => Command::Undo;
    Command::Redo => "edit.redo", "Redo", ["repeat change"],
        "Redo one pending byte edit", Editor,
        [] => Command::Redo;
    Command::ToggleBlock => "block.toggle", "Mark a block", ["select", "selection", "start block", "end block"],
        "Start, finish, or clear a block mark at the file cursor", Editor,
        [] => Command::ToggleBlock;
    Command::ClearBlock => "block.clear", "Clear block selection", ["unmark", "deselect"],
        "Clear the current block mark", Editor,
        [] => Command::ClearBlock;
    Command::SelectWholeBlock => "block.select-all", "Select all bytes", ["mark file"],
        "Mark the entire nonempty file", Editor,
        [] => Command::SelectWholeBlock;
    Command::SelectFileBlock(FileRange { offset, len }) => "block.select-file-range", "Select a range of offsets", ["mark range"],
        "Mark an exact nonempty physical file range and move to its start", Editor,
        [offset: FileOffset => offset, length: u64 => len] => Command::SelectFileBlock(FileRange { offset, len: length });
    Command::ResizeBlock => "block.resize", "Move the end of the block here", ["extend selection", "shrink selection"],
        "Move the nearer endpoint of a fixed block to the cursor", Editor,
        [] => Command::ResizeBlock;
    Command::ShiftBlock(delta) => "block.shift", "Move the block mark", ["shift selection"],
        "Move the mark of a finished block by a signed byte count; the bytes stay", Editor,
        [delta: i64 => delta] => Command::ShiftBlock(delta);
    Command::GotoBlockBoundary(boundary) => "block.goto-boundary", "Go to the start or end of the block", ["selection start", "selection end"],
        "Go to the first or last selected byte", Editor,
        [boundary: BlockBoundary => boundary] => Command::GotoBlockBoundary(boundary);
    Command::FillBlock(pattern) => "block.fill", "Fill selected block", ["pattern", "zero", "wipe"],
        "Check and stage a repeated pattern over the completed block", Editor,
        [pattern: BlockPattern => pattern] => Command::FillBlock(pattern);
    Command::FillBlockRandom { seed } => "block.fill-random", "Fill block with random bytes", ["noise", "randomize"],
        "Stage the random bytes of a seed over the completed block. The same seed gives the same bytes", Editor,
        [seed: u64 => seed] => Command::FillBlockRandom { seed };
    Command::ExportBlock => "block.export", "Export selected block", ["save selection", "write block", "dump", "extract bytes"],
        "Request platform export of the fixed file range", Frontend,
        [] => Command::ExportBlock;
    Command::PrintBlock => "block.print", "Print selected block as text", ["hex dump", "listing", "disassembly listing", "export text"],
        "Export a formatted text dump of the fixed block", Frontend,
        [] => Command::PrintBlock;
    Command::OpenBlockImport => "block.import", "Import a block from a file", ["read block", "insert file", "load bytes"],
        "Request a file range to import at the current position", Frontend,
        [] => Command::OpenBlockImport;
    Command::OpenStrings => "tools.strings", "Find strings", ["text list", "extract strings"],
        "Open bounded string collection in the current document", Frontend,
        [] => Command::OpenStrings;
    Command::GotoString(index) => "navigate.string", "Go to a string", ["jump to text"],
        "Go to a result on the current string page", Editor,
        [index: usize => index] => Command::GotoString(index);
    Command::FindStringReferences(index) => "analysis.string-references", "Find references to a string", ["xref", "uses of text"],
        "Find references to the address of a current string result", Editor,
        [index: usize => index] => Command::FindStringReferences(index);
    Command::ExportScreen => "view.export-screen", "Save the screen as text", ["screenshot", "capture", "print screen"],
        "Request a snapshot of the rendered view", Frontend,
        [] => Command::ExportScreen;
    Command::PreviewPeChecksum => "repair.pe-checksum", "Review PE checksum", ["fix checksum", "repair checksum", "image checksum"],
        "Preview a PE image checksum update", Frontend,
        [] => Command::PreviewPeChecksum;
    Command::ShowAddresses => "navigate.show-addresses", "Addresses of this byte", ["rva", "section of the cursor", "file offset"],
        "Show the file offset, the address, the RVA and the section of the cursor", Frontend,
        [] => Command::ShowAddresses;
    Command::ReviewPatches => "patch.review", "Review pending changes", ["patches", "diff", "modified bytes", "compare with original"],
        "Review original and current ranges of pending document changes", Frontend,
        [] => Command::ReviewPatches;
    Command::ExportPatch => "patch.export", "Export a patch", ["patches", "hbp", "save changes as patch"],
        "Request a reproducible patch export without saving the source", Frontend,
        [] => Command::ExportPatch;
    Command::ImportPatch => "patch.import", "Apply a patch file", ["patches", "hbp", "load changes", "import patch"],
        "Put the changes of a checked patch file into the edit", Frontend,
        [] => Command::ImportPatch;
    Command::OpenCalculator => "tools.calculator", "Calculator", ["evaluate", "expression", "convert number", "hex to decimal"],
        "Open the read-only 64-bit calculator: wrapping/checked arithmetic and :le/:be value reads", Frontend,
        [] => Command::OpenCalculator;
    Command::Bookmark(BookmarkCommand::Store(BookmarkViewport { top, column })) => "bookmark.store", "Set a bookmark", ["remember position"],
        "Store the current view position", Editor,
        [top: FileOffset => top, column: u16 => column] => Command::Bookmark(BookmarkCommand::Store(BookmarkViewport { top, column }));
    Command::Bookmark(BookmarkCommand::Recall) => "bookmark.recall", "Go to the active bookmark", ["return to bookmark"],
        "Restore the active bookmark in the current view", Editor,
        [] => Command::Bookmark(BookmarkCommand::Recall);
    Command::Bookmark(BookmarkCommand::Select(slot)) => "bookmark.select", "Go to a numbered bookmark", ["return to bookmark"],
        "Select and restore a numbered bookmark in the current view", Editor,
        [slot: NonZeroU8 => NonZeroU8::new(slot)?] => Command::Bookmark(BookmarkCommand::Select(slot.get()));
    Command::Bookmark(BookmarkCommand::Delete) => "bookmark.delete", "Delete the active bookmark", ["remove bookmark"],
        "Delete the active bookmark from the current view", Editor,
        [] => Command::Bookmark(BookmarkCommand::Delete);
    Command::Bookmark(BookmarkCommand::Clear) => "bookmark.clear", "Clear all bookmarks", ["remove bookmarks"],
        "Clear bookmarks in all views of the current document", Editor,
        [] => Command::Bookmark(BookmarkCommand::Clear);
    Command::Move(delta) => "navigate.move", "Move by bytes", ["cursor"],
        "Move by a signed byte count, clamped to the document", Editor,
        [delta: i64 => delta] => Command::Move(delta);
    Command::Goto(offset) => "navigate.goto", "Go to a file offset", ["jump", "position"],
        "Move to a raw file offset, clamped to the document", Editor,
        [offset: FileOffset => offset] => Command::Goto(offset);
    Command::MoveRows { rows, width } => "navigate.rows", "Move by rows", ["cursor", "scroll"],
        "Move by a signed number of rows of a width in bytes and keep the column", Editor,
        [rows: i64 => rows, width: NonZeroU16 => width] => Command::MoveRows { rows, width };
    Command::GotoRowStart { width, phase } => "navigate.row-start", "Go to the start of the row", ["line start", "home"],
        "Select the first byte of the row, whose rows start at a phase plus a multiple of the width", Editor,
        [width: NonZeroU16 => width, phase: u8 => phase] => Command::GotoRowStart { width, phase };
    Command::GotoRowEnd { width, phase, eof } => "navigate.row-end", "Go to the end of the row", ["line end"],
        "Select the last byte of the row, or in an edit the position after the last byte of the file", Editor,
        [width: NonZeroU16 => width, phase: u8 => phase, eof: bool => eof] => Command::GotoRowEnd { width, phase, eof };
    Command::MoveTextRows(rows) => "navigate.text-rows", "Move by text rows", ["cursor", "scroll"],
        "Move by a signed number of rows of the Text view", Editor,
        [rows: i64 => rows] => Command::MoveTextRows(rows);
    Command::MoveOnScreen { key, rows, width, inside } => "navigate.screen", "Press a movement key", ["cursor", "scroll", "page"],
        "Repeat a movement key: to the start of the row, then by rows of a width in bytes or by instructions", Editor,
        [key: RowKey => key, rows: i32 => rows, width: Option<NonZeroU16> => width, inside: u64 => inside] => Command::MoveOnScreen { key, rows, width, inside };
    Command::GotoHexEof => "navigate.hex-eof", "Go behind the last byte", ["end of file", "eof"],
        "Select the position after the last byte in Hex or Decode edit", Editor,
        [] => Command::GotoHexEof;
    Command::GotoTextEof => "navigate.text-eof", "Go behind the last text byte", ["end of file", "eof"],
        "Select the empty row after the last Text byte", Editor,
        [] => Command::GotoTextEof;
    Command::GotoDotted(address) => "navigate.dotted", "Go to a virtual address or RVA", ["jump"],
        "Follow a dotted virtual address or PE RVA", Editor,
        [address: u64 => address] => Command::GotoDotted(address);
    Command::GotoPeSectionOffset(offset) => "navigate.pe-section-offset", "Go to an offset in the section", ["jump", "pe section"],
        "Follow an offset within the current PE section", Editor,
        [offset: u64 => offset] => Command::GotoPeSectionOffset(offset);
    Command::GotoDos(DosAddress { segment, offset }) => "navigate.dos", "Go to a DOS segment and offset", ["jump", "far address"],
        "Go to file-backed bytes at a DOS load-relative segment:offset", Editor,
        [segment: u16 => segment, offset: u16 => offset] => Command::GotoDos(DosAddress { segment, offset });
    Command::GotoVirtual(address) => "navigate.virtual", "Go to a virtual address", ["jump", "va"],
        "Translate an absolute virtual address to file bytes", Editor,
        [address: VirtualAddress => address] => Command::GotoVirtual(address);
    Command::GotoEntry => "navigate.entry", "Go to the entry point", ["start of program", "oep", "main"],
        "Go to the selected image's file-backed entry point", Editor,
        [] => Command::GotoEntry;
    Command::GotoRegion(index) => "navigate.region", "Go to a section or segment", ["jump", "load region"],
        "Go to a selected file-backed section or segment", Editor,
        [index: usize => index] => Command::GotoRegion(index);
    Command::GotoFileTarget(offset) => "navigate.file-target", "Follow a file offset", ["jump to offset"],
        "Visit a checked file offset and keep the view origin", Editor,
        [offset: FileOffset => offset] => Command::GotoFileTarget(offset);
    Command::OpenCursorOffsets(CursorOffsetMenu::Table) => "navigate.offset-table", "Inspect pointer values", ["offset table", "pointers", "endian"],
        "Browse checked pointer values near the cursor", Frontend,
        [] => Command::OpenCursorOffsets(CursorOffsetMenu::Table);
    Command::OpenCursorOffsets(CursorOffsetMenu::Absolute) => "navigate.offset-absolute", "Follow an absolute offset", ["pointer", "jump"],
        "Choose an offset value and destination view", Frontend,
        [] => Command::OpenCursorOffsets(CursorOffsetMenu::Absolute);
    Command::OpenCursorOffsets(CursorOffsetMenu::Relative) => "navigate.offset-relative", "Follow a relative offset", ["displacement", "jump"],
        "Choose an unsigned displacement to add to the cursor", Frontend,
        [] => Command::OpenCursorOffsets(CursorOffsetMenu::Relative);
    Command::FollowCursorOffset { source, target } => "navigate.follow-offset", "Follow the value at the cursor", ["pointer", "jump"],
        "Read and follow a value through the shared navigation history", Editor,
        [source: FileOffset => source, target: CursorOffsetTarget => target] => Command::FollowCursorOffset { source, target };
    Command::GotoLastSearchHit => "navigate.last-search-hit", "Go to the last match", ["last found", "search result"],
        "Go to the last recorded byte search match", Editor,
        [] => Command::GotoLastSearchHit;
    Command::GotoInterruptedSearch => "navigate.interrupted-search", "Go to where the search stopped", ["canceled search"],
        "Go to the position where Esc stopped the last pattern search", Editor,
        [] => Command::GotoInterruptedSearch;
    Command::GotoStructure(reference) => "navigate.structure-target", "Follow a header record", ["metadata", "jump"],
        "Follow a checked metadata target in the current image generation", Editor,
        [generation: u64 => reference.generation, slice_offset: FileOffset => reference.slice.offset, slice_length: u64 => reference.slice.len, selected_slice: Option<usize> => reference.selected_slice, index: usize => reference.index] => Command::GotoStructure(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::GotoStructureInCode(reference) => "navigate.structure-decode", "Follow a header record to code", ["metadata", "jump"],
        "Follow a checked metadata target and open Decode", Editor,
        [generation: u64 => reference.generation, slice_offset: FileOffset => reference.slice.offset, slice_length: u64 => reference.slice.len, selected_slice: Option<usize> => reference.selected_slice, index: usize => reference.index] => Command::GotoStructureInCode(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::GotoStructureInHex(reference) => "navigate.structure-hex", "Follow a header record to Hex", ["metadata", "jump"],
        "Follow a checked metadata target and open Hex", Editor,
        [generation: u64 => reference.generation, slice_offset: FileOffset => reference.slice.offset, slice_length: u64 => reference.slice.len, selected_slice: Option<usize> => reference.selected_slice, index: usize => reference.index] => Command::GotoStructureInHex(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::GotoStructureRecord(reference) => "navigate.structure-record", "Go to the bytes of a header record", ["metadata", "jump"],
        "Go to the exact backing bytes of a metadata record", Editor,
        [generation: u64 => reference.generation, slice_offset: FileOffset => reference.slice.offset, slice_length: u64 => reference.slice.len, selected_slice: Option<usize> => reference.selected_slice, index: usize => reference.index] => Command::GotoStructureRecord(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::OpenInstructionRelocations => "analysis.instruction-relocations", "Instruction relocations", ["fixups", "relocation table", "dos", "pe"],
        "List DOS or PE loader relocations that write to the current Decode instruction", Editor,
        [] => Command::OpenInstructionRelocations;
    Command::GotoInstructionRelocation(reference) => "navigate.instruction-relocation", "Go to a relocation record", ["fixups", "jump"],
        "Open the raw record of a checked relocation that writes to the current instruction", Editor,
        [generation: u64 => reference.generation, slice_offset: FileOffset => reference.slice.offset, slice_length: u64 => reference.slice.len, selected_slice: Option<usize> => reference.selected_slice, index: usize => reference.index] => Command::GotoInstructionRelocation(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::SelectSlice(index) => "analysis.select-slice", "Choose a universal binary member", ["fat", "mach-o slice", "architecture"],
        "Select a universal Mach-O image independently of host CPU", Editor,
        [index: usize => index] => Command::SelectSlice(index);
    Command::SetDecodeMode(mode) => "analysis.set-architecture", "Choose the processor", ["decoder", "architecture", "cpu", "bitness"],
        "Select an instruction architecture or restore automatic inference", Editor,
        [mode: Option<DecodeMode> => mode] => Command::SetDecodeMode(mode);
    Command::SetAddressMap(map) => "analysis.set-address-map", "Choose the address map", ["plugin map", "memory map"],
        "Use an extension's address map, none, or the automatic choice", Editor,
        [map: crate::address_map::MapChoice => map] => Command::SetAddressMap(map);
    Command::SelectBank { slot, bank } => "analysis.select-bank", "Choose a memory bank", ["bank switching", "mapper"],
        "Show a bank in a slot of the extension's address map", Editor,
        [slot: usize => slot, bank: usize => bank] => Command::SelectBank { slot, bank };
    Command::SetFormatView(view) => "analysis.set-format-view", "Choose the format view", ["plugin headers"],
        "Use an extension's F8 pages, none, or the automatic choice", Editor,
        [view: crate::format_view::ViewChoice => view] => Command::SetFormatView(view);
    Command::SetPixelView(view) => "analysis.set-pixel-view", "Choose the pixel view", ["plugin graphics", "tiles"],
        "Let an extension's pixel view open for any file, none, or the automatic choice", Editor,
        [view: crate::pixels::PixelChoice => view] => Command::SetPixelView(view);
    Command::ViewControl(ViewControl::AddressMap) => "analysis.open-address-map", "Show the address map", ["banks", "vectors", "memory map"],
        "List the slots, banks, and vectors of the extension's address map", Frontend,
        [] => Command::ViewControl(ViewControl::AddressMap);
    Command::SetCpuProfile(profile) => "analysis.set-cpu-profile", "Choose the instruction set level", ["cpu profile", "processor model"],
        "Qualify Decode rows with a CPU profile or restore backend defaults", Editor,
        [profile: Option<CpuProfile> => profile] => Command::SetCpuProfile(profile);
    Command::SetArmRevision(revision) => "analysis.set-arm-revision", "Choose the ARM version", ["armv7", "armv8", "thumb"],
        "Select the ARM architecture version of Decode or restore unrestricted decoding", Editor,
        [revision: Option<ArmRevision> => revision] => Command::SetArmRevision(revision);
    Command::SetEndian(order) => "analysis.set-endian", "Choose the byte order of code", ["endian", "big-endian", "little-endian"],
        "Override instruction byte order or restore the declared order", Editor,
        [order: Option<Endian> => order] => Command::SetEndian(order);
    Command::OpenDisplayBase => "view.open-display-base", "Set display base", ["address base", "rebase view"],
        "Open the presentation base prompt in Hex or Code view", Frontend,
        [] => Command::OpenDisplayBase;
    Command::ToggleFileOffsets => "view.toggle-file-offsets", "Switch addresses and file offsets", ["mapped", "va", "raw offsets"],
        "Toggle between virtual addresses and file offsets", Editor,
        [] => Command::ToggleFileOffsets;
    Command::SetDisplayBase(expression) => "view.set-display-base", "Apply a display base", ["address base", "rebase view"],
        "Apply a signed presentation base or anchor the current address at a target", Editor,
        [expression: DisplayBaseRequest => expression] => Command::SetDisplayBase(expression);
    Command::SetRawBase(address) => "analysis.set-raw-base", "Read as raw code at an address", ["firmware", "shellcode", "load address"],
        "Select raw interpretation with an explicit virtual base", Editor,
        [address: VirtualAddress => address] => Command::SetRawBase(address);
    Command::SetDosCom(enabled) => "analysis.set-dos-com", "Read as a DOS COM program", ["com file"],
        "Use the DOS COM program mapping at 0100h or restore executable detection", Editor,
        [enabled: bool => enabled] => Command::SetDosCom(enabled);
    Command::SetRaw(raw) => "analysis.set-raw", "Read as raw bytes", ["ignore header", "binary"],
        "Select raw interpretation or restore executable detection", Editor,
        [raw: bool => raw] => Command::SetRaw(raw);
    Command::OpenReferenceList { scope, raw_pointers } => "analysis.reference-list", "List references", ["xrefs", "uses", "callers"],
        "Open paged references to the cursor in an image, region, or completed block", Editor,
        [scope: Option<ReferenceScope> => scope, raw_pointers: Option<bool> => raw_pointers] => Command::OpenReferenceList { scope, raw_pointers };
    Command::ChangeReferencePage(backward) => "analysis.reference-page", "Show another page of references", ["xrefs", "uses"],
        "Read the next or previous reference page", Editor,
        [backward: bool => backward] => Command::ChangeReferencePage(backward);
    Command::FollowReferenceHit(index) => "navigate.reference-hit", "Go to a listed reference", ["xref", "caller"],
        "Go to a result on the current reference page", Editor,
        [index: usize => index] => Command::FollowReferenceHit(index);
    Command::CloseReferenceList => "analysis.close-reference-list", "Close the reference list", ["xrefs"],
        "Close the reference list and cancel its scan", Editor,
        [] => Command::CloseReferenceList;
    Command::FindReferences => "analysis.find-references", "Find references", ["xref", "uses", "callers", "who calls"],
        "Find the first reference to the cursor address", Editor,
        [] => Command::FindReferences;
    Command::NextReference => "analysis.next-reference", "Go to next reference", ["xref", "next caller"],
        "Continue the current reference search", Editor,
        [] => Command::NextReference;
    Command::ToggleReferenceAlignment => "analysis.toggle-reference-alignment", "Switch the step of reference scans", ["bytewise", "alignment"],
        "Toggle between instruction and byte alignment for reference searches", Editor,
        [] => Command::ToggleReferenceAlignment;
    Command::FollowBranch(index) => "navigate.follow-branch", "Follow a branch", ["jump target", "call target"],
        "Follow a numbered destination from freshly decoded bytes", Editor,
        [index: usize => index] => Command::FollowBranch(index);
    Command::OpenBranchSlot(index) => "navigate.open-branch-slot", "Open the pointer of a branch", ["import slot", "indirect call"],
        "Open a numbered branch's checked pointer slot in Hex", Editor,
        [index: usize => index] => Command::OpenBranchSlot(index);
    Command::ReturnBranch => "navigate.return-branch", "Return from a branch", ["back"],
        "Restore the position before a branch or cycle through reference hits", Editor,
        [] => Command::ReturnBranch;
    Command::GoForward => "navigate.forward", "Go forward again", ["next location", "redo jump"],
        "Go to the place that the last return left", Editor,
        [] => Command::GoForward;
    Command::ReturnNavigation => "navigate.return", "Return to previous location", ["back", "go back"],
        "Return from the latest available view navigation", Editor,
        [] => Command::ReturnNavigation;
    Command::MoveCode(delta) => "navigate.code", "Move by instructions", ["cursor"],
        "Advance decoded instructions or retrace visited boundaries", Editor,
        [delta: i32 => delta] => Command::MoveCode(delta);
    Command::ResyncCode => "analysis.resynchronize", "Restart decoding here", ["realign instructions", "resync"],
        "Restart decoding at the current file offset", Editor,
        [] => Command::ResyncCode;
    Command::SetMode(mode) => "view.set-mode", "Switch the view", ["text", "hex", "code", "disassembly"],
        "Select the Hex, Text, or Code view", Editor,
        [mode: ViewMode => mode] => Command::SetMode(mode);
    Command::CycleMode => "view.cycle-mode", "Switch to the next view", ["text", "hex", "code", "disassembly"],
        "Cycle through Text, Hex, and Code views", Editor,
        [] => Command::CycleMode;
    Command::ViewControl(ViewControl::AlertSound) => "view.toggle-alert-sound", "Switch the sound of alerts", ["bell", "beep", "mute", "silence"],
        "Switch the sound that goes with a red window", Frontend,
        [] => Command::ViewControl(ViewControl::AlertSound);
    Command::ViewControl(ViewControl::ForgetSavedEdits) => "file.forget-saved-edits", "Forget the saved edits of this file", ["clear undo history", "delete history"],
        "Delete the values that saved edits of this file replaced", Frontend,
        [] => Command::ViewControl(ViewControl::ForgetSavedEdits);
    Command::ViewControl(ViewControl::Differences) => "view.hiew-changes", "What is not as in HIEW", ["compatibility", "changes from hiew"],
        "List what works in another way than in HIEW 8.63, with the reasons", Frontend,
        [] => Command::ViewControl(ViewControl::Differences);
    Command::ViewControl(ViewControl::Help) => "view.help", "Help and shortcuts", ["keys", "manual"],
        "Open contextual Help", Frontend,
        [] => Command::ViewControl(ViewControl::Help);
    Command::ViewControl(ViewControl::Mode) => "view.choose-mode", "Choose the view", ["text", "hex", "decode", "disassembly"],
        "Choose Text, Hex, or Decode", Frontend,
        [] => Command::ViewControl(ViewControl::Mode);
    Command::ViewControl(ViewControl::Goto) => "navigate.open-goto", "Go to an address", ["goto", "jump", "offset", "percent"],
        "Open the address prompt", Frontend,
        [] => Command::ViewControl(ViewControl::Goto);
    Command::ViewControl(ViewControl::CopyAddress) => "navigate.copy-address", "Copy current address", ["clipboard"],
        "Copy the displayed address", Frontend,
        [] => Command::ViewControl(ViewControl::CopyAddress);
    Command::ViewControl(ViewControl::CopyBlockBytes) => "block.copy-bytes", "Copy block bytes to the clipboard", ["copy hex", "hex digits"],
        "Copy the bytes of the fixed block as pairs of hex digits", Frontend,
        [] => Command::ViewControl(ViewControl::CopyBlockBytes);
    Command::ViewControl(ViewControl::CopyBlockText) => "block.copy-text", "Copy block text to the clipboard", ["copy text", "copy string"],
        "Copy the characters that Hex shows for the fixed block", Frontend,
        [] => Command::ViewControl(ViewControl::CopyBlockText);
    Command::ViewControl(ViewControl::PasteDump) => "edit.paste-dump", "Paste a hex dump", ["xxd", "hexdump", "clipboard"],
        "Review the bytes of a hex dump on the clipboard and paste them", Frontend,
        [] => Command::ViewControl(ViewControl::PasteDump);
    Command::ViewControl(ViewControl::PasteNumbers) => "edit.paste-numbers", "Paste numbers", ["words", "byte order", "clipboard"],
        "Review the numbers on the clipboard and paste them with a size and a byte order", Frontend,
        [] => Command::ViewControl(ViewControl::PasteNumbers);
    Command::ViewControl(ViewControl::Search) => "search.open", "Find bytes, text or code", ["search", "hex pattern", "instruction"],
        "Open the pattern prompt", Frontend,
        [] => Command::ViewControl(ViewControl::Search);
    Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Short)) => "search.open-16-bytes", "Find the 16 bytes at the cursor", ["search", "same bytes"],
        "Open Search with 16 bytes from the cursor", Frontend,
        [] => Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Short));
    Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Long)) => "search.open-48-bytes", "Find the 48 bytes at the cursor", ["search", "same bytes"],
        "Open Search with 48 bytes from the cursor", Frontend,
        [] => Command::ViewControl(ViewControl::SearchBytes(SearchSeed::Long));
    Command::ViewControl(ViewControl::SearchFiles) => "search.files", "Search several files", ["grep", "multiple files", "file set"],
        "Review and search an explicit set of files", Frontend,
        [] => Command::ViewControl(ViewControl::SearchFiles);
    Command::ViewControl(ViewControl::ReplaceCurrent) => "search.replace", "Find and replace", ["substitute", "change all"],
        "Search and replace in the current file", Frontend,
        [] => Command::ViewControl(ViewControl::ReplaceCurrent);
    Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Block)) => "crypt.block", "Transform selected block", ["crypt", "encrypt", "decrypt", "xor"],
        "Open Crypt for the marked block", Frontend,
        [] => Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Block));
    Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Value)) => "crypt.value", "Transform the value at the cursor", ["crypt", "encrypt", "decrypt", "xor"],
        "Open Crypt for the value at the cursor", Frontend,
        [] => Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Value));
    Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Settings)) => "crypt.settings", "Crypt settings", ["encryption program", "xor"],
        "Configure the Crypt program and parameters", Frontend,
        [] => Command::ViewControl(ViewControl::Crypt(crate::TransformAction::Settings));
    Command::ViewControl(ViewControl::CountMatches) => "search.count", "Count the matches", ["how many", "occurrences", "number of hits"],
        "Count the matches of the last pattern in its area without moving", Frontend,
        [] => Command::ViewControl(ViewControl::CountMatches);
    Command::ViewControl(ViewControl::RepeatSearch) => "search.repeat", "Find next match", ["search again"],
        "Repeat the last search", Frontend,
        [] => Command::ViewControl(ViewControl::RepeatSearch);
    Command::ViewControl(ViewControl::ReverseSearch) => "search.reverse-direction", "Reverse search direction", ["search backward", "find previous"],
        "Reverse the search direction", Frontend,
        [] => Command::ViewControl(ViewControl::ReverseSearch);
    Command::ViewControl(ViewControl::FindDifferentByte) => "search.different-byte", "Find different byte", ["skip zeros", "end of padding"],
        "Find a byte different from the one under the cursor", Frontend,
        [] => Command::ViewControl(ViewControl::FindDifferentByte);
    Command::ViewControl(ViewControl::Header) => "analysis.open-header", "Executable headers", ["pe", "elf", "mach-o", "sections", "imports", "file format"],
        "Inspect the executable", Frontend,
        [] => Command::ViewControl(ViewControl::Header);
    Command::ViewControl(ViewControl::Profiles) => "analysis.choose-profile", "Choose the decoder", ["processor", "architecture", "cpu"],
        "Choose a decoder profile", Frontend,
        [] => Command::ViewControl(ViewControl::Profiles);
    Command::ViewControl(ViewControl::Bitness) => "analysis.cycle-x86-width", "Switch 16, 32 and 64-bit code", ["bitness", "x86 mode", "thumb"],
        "Cycle the x86 or ARM decoding width", Frontend,
        [] => Command::ViewControl(ViewControl::Bitness);
    Command::ViewControl(ViewControl::ToggleDisassembler) => "analysis.toggle-x86-arm", "Switch x86 and ARM", ["processor", "architecture"],
        "Switch Decode between x86 and ARM", Frontend,
        [] => Command::ViewControl(ViewControl::ToggleDisassembler);
    Command::ViewControl(ViewControl::NarrowOpcodeColumn) => "analysis.narrow-opcode-column", "Narrow the byte column", ["opcode width"],
        "Shorten the Decode opcode column", Frontend,
        [] => Command::ViewControl(ViewControl::NarrowOpcodeColumn);
    Command::ViewControl(ViewControl::WidenOpcodeColumn) => "analysis.widen-opcode-column", "Widen the byte column", ["opcode width"],
        "Widen the Decode opcode column", Frontend,
        [] => Command::ViewControl(ViewControl::WidenOpcodeColumn);
    Command::ViewControl(ViewControl::CodeRow) => "analysis.show-row", "Show the complete row", ["full instruction", "long line"],
        "Show the complete Decode row", Frontend,
        [] => Command::ViewControl(ViewControl::CodeRow);
    Command::ViewControl(ViewControl::CompareFile) => "file.compare", "Compare with another file", ["diff", "two files", "versions"],
        "Show the document and another file one above the other with their differences", Frontend,
        [] => Command::ViewControl(ViewControl::CompareFile);
    Command::ViewControl(ViewControl::ShareSession) => "session.share", "Share this session", ["mcp", "assistant", "ai", "agent", "remote control"],
        "Let one program of yours, such as an AI assistant, work in this session through MCP", Frontend,
        [] => Command::ViewControl(ViewControl::ShareSession);
    Command::ViewControl(ViewControl::HighlightCode) => "view.highlight-code", "Highlight a text in Decode", ["same operand", "register", "mark text"],
        "Show every place on the screen that has the entered text", Frontend,
        [] => Command::ViewControl(ViewControl::HighlightCode);
    Command::ViewControl(ViewControl::ToggleCodeImportNames) => "analysis.toggle-import-names", "Show or hide names in code", ["imports", "comments", "symbols"],
        "Show or hide names, comments and ARM PC-relative targets in Decode", Frontend,
        [] => Command::ViewControl(ViewControl::ToggleCodeImportNames);
    Command::ViewControl(ViewControl::ToggleNeOrdinalNames) => "analysis.toggle-ne-ordinals", "Show or load ordinal names", ["ne", "imports"],
        "Load or show NE ordinal names in Decode", Frontend,
        [] => Command::ViewControl(ViewControl::ToggleNeOrdinalNames);
    Command::ViewControl(ViewControl::Insert) => "edit.open-insert", "Insert bytes", ["add bytes", "grow file"],
        "Insert bytes at the cursor", Frontend,
        [] => Command::ViewControl(ViewControl::Insert);
    Command::ViewControl(ViewControl::Quit) => "view.quit", "Quit", ["exit", "leave"],
        "Exit while keeping the modification time", Frontend,
        [] => Command::ViewControl(ViewControl::Quit);
    Command::ViewControl(ViewControl::TextWrap) => "text.toggle-wrap", "Switch line wrapping", ["long lines", "word wrap"],
        "Toggle line wrapping", Frontend,
        [] => Command::ViewControl(ViewControl::TextWrap);
    Command::ViewControl(ViewControl::TextLineFeed) => "text.choose-line-feed", "Choose the line ending", ["crlf", "newline", "delimiter"],
        "Choose the line delimiter", Frontend,
        [] => Command::ViewControl(ViewControl::TextLineFeed);
    Command::ViewControl(ViewControl::TextTables) => "text.choose-table", "Choose a character table", ["code page", "translation", "xlat"],
        "Choose a display translation table", Frontend,
        [] => Command::ViewControl(ViewControl::TextTables);
    Command::ViewControl(ViewControl::TextEncoding) => "text.choose-encoding", "Choose the text encoding", ["utf-8", "utf-16", "charset", "code page"],
        "Choose the Text encoding", Frontend,
        [] => Command::ViewControl(ViewControl::TextEncoding);
    Command::ViewControl(ViewControl::TextTabs) => "text.toggle-tabs", "Switch tab expansion", ["tabs"],
        "Toggle tab expansion", Frontend,
        [] => Command::ViewControl(ViewControl::TextTabs);
    Command::ViewControl(ViewControl::TextRuler) => "text.show-ruler", "Show the text ruler", ["column numbers"],
        "Number the visible Text columns until the next key", Frontend,
        [] => Command::ViewControl(ViewControl::TextRuler);
    Command::ViewControl(ViewControl::TextScreenRuler) => "text.show-screen-ruler", "Show the screen ruler", ["column numbers"],
        "Number the screen columns of Text from one until the next key", Frontend,
        [] => Command::ViewControl(ViewControl::TextScreenRuler);
    Command::ViewControl(ViewControl::HexRowWidth) => "view.toggle-hex-width", "Switch the width of Hex rows", ["bytes per row", "columns"],
        "Switch Hex between the adaptive and the fixed row width", Frontend,
        [] => Command::ViewControl(ViewControl::HexRowWidth);
    Command::ViewControl(ViewControl::AlignHexRow) => "view.align-hex-row", "Start a row at the cursor", ["align rows"],
        "Start a Hex row at the current byte, or restore the rows", Frontend,
        [] => Command::ViewControl(ViewControl::AlignHexRow);
    Command::ViewControl(ViewControl::ShiftBlockBack) => "block.shift-back", "Move the block mark back", ["shift selection"],
        "Move the block mark one Hex row back; the bytes stay", Frontend,
        [] => Command::ViewControl(ViewControl::ShiftBlockBack);
    Command::ViewControl(ViewControl::ShiftBlockForward) => "block.shift-forward", "Move the block mark forward", ["shift selection"],
        "Move the block mark one Hex row forward; the bytes stay", Frontend,
        [] => Command::ViewControl(ViewControl::ShiftBlockForward);
    Command::ViewControl(ViewControl::FileInformation) => "file.information", "File information", ["size", "date", "attributes", "properties"],
        "Show the name, size and times of the current file", Frontend,
        [] => Command::ViewControl(ViewControl::FileInformation);
    Command::ViewControl(ViewControl::RecordMacro) => "macro.record", "Record a macro", ["start recording", "stop recording"],
        "Start or stop recording commands", Frontend,
        [] => Command::ViewControl(ViewControl::RecordMacro);
    Command::ViewControl(ViewControl::Macros) => "macro.open", "Macros", ["play macro", "replay", "slots"],
        "Open the macro list", Frontend,
        [] => Command::ViewControl(ViewControl::Macros);
    Command::BrowseFiles => "file.browse", "Open a file", ["files", "directory", "browse"],
        "Open the file selection dialog from view mode", Frontend,
        [] => Command::BrowseFiles;
    Command::FileNavigation(FileNavigation::History) => "file.history", "Recent files", ["history", "reopen"],
        "List visited files and their last positions", Frontend,
        [] => Command::FileNavigation(FileNavigation::History);
    Command::FileNavigation(FileNavigation::NextRecent) => "file.next-recent", "Next recent file", ["switch file"],
        "Cycle to the next visited file", Frontend,
        [] => Command::FileNavigation(FileNavigation::NextRecent);
    Command::FileNavigation(FileNavigation::Arguments) => "file.arguments", "Files of the command line", ["arguments"],
        "List files provided on the command line", Frontend,
        [] => Command::FileNavigation(FileNavigation::Arguments);
    Command::FileNavigation(FileNavigation::PreviousArgument) => "file.previous-argument", "Previous file of the command line", ["arguments", "switch file"],
        "Open the previous command-line file", Frontend,
        [] => Command::FileNavigation(FileNavigation::PreviousArgument);
    Command::FileNavigation(FileNavigation::NextArgument) => "file.next-argument", "Next file of the command line", ["arguments", "switch file"],
        "Open the next command-line file", Frontend,
        [] => Command::FileNavigation(FileNavigation::NextArgument);
    Command::FileNavigation(FileNavigation::SaveState) => "file.save-state", "Save the session state", ["positions", "remember session"],
        "Save analysis metadata and native session positions", Frontend,
        [] => Command::FileNavigation(FileNavigation::SaveState);
    Command::FileNavigation(FileNavigation::Reload) => "file.reload", "Reload current file", ["reopen"],
        "Reopen the current path and refresh the view", Frontend,
        [] => Command::FileNavigation(FileNavigation::Reload);
    Command::FileNavigation(FileNavigation::Reread) => "file.reread", "Read the file again", ["refresh", "changed on disk"],
        "Refresh the current file only if the path still names it", Frontend,
        [] => Command::FileNavigation(FileNavigation::Reread);
    Command::FileNavigation(FileNavigation::Close) => "file.close", "Close file", ["leave file"],
        "Close the current file and return to the last visit or Files", Frontend,
        [] => Command::FileNavigation(FileNavigation::Close);
    Command::Save => "file.save", "Save changes", ["write file", "update"],
        "Request persistence of the active edit transaction", Frontend,
        [] => Command::Save;
    Command::SaveCopy => "file.save-copy", "Save a copy", ["save as", "write to another file"],
        "Request a new file containing the current logical bytes", Frontend,
        [] => Command::SaveCopy;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, MemorySource};
    use serde_json::json;

    #[test]
    fn each_schema_decodes_a_request_with_the_same_stable_id() {
        for info in COMMANDS {
            let arguments: Map<String, Value> = info
                .arguments
                .iter()
                .filter(|argument| argument.required)
                .map(|argument| {
                    let value = if let Some(choice) = argument.choices.first() {
                        json!(choice)
                    } else {
                        match argument.kind {
                            "annotation-text" => json!("entry"),
                            "boolean" => json!(false),
                            "byte-pattern" | "encoded-character-bytes" => json!([0x90]),
                            "display-base-expression" => json!("*0x100"),
                            "cursor-offset-target" => json!({"width": "word", "mode": "hex"}),
                            "reviewed-assembly-patch" => json!({
                                "offset": 0, "address": 0, "span": 1, "mode": "x86-32",
                                "encoding": [0x90], "padding": "preserve",
                                "original_sha256": vec![0_u8; 32],
                            }),
                            _ => json!(1),
                        }
                    };
                    (argument.name.to_owned(), value)
                })
                .collect();
            let resolved = resolve_command(info.id, &arguments).unwrap_or_else(|error| {
                panic!("schema entry {} failed to decode: {error}", info.id)
            });
            assert_eq!(resolved.id(), info.id);
            let encoded = serde_json::to_vec(&resolved.request().unwrap()).unwrap();
            let request: CommandRequest = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(request.resolve().unwrap(), resolved, "{}", info.id);
        }
    }

    #[test]
    fn set_color_takes_a_name_or_a_palette_attribute() {
        let request = |color: Value| {
            resolve_command(
                "annotations.set-color",
                &Map::from_iter([("color".into(), color)]),
            )
        };
        for (color, expected) in [
            (json!("magenta"), SavedColor::Named(MarkColor::Magenta)),
            (json!("4F"), SavedColor::Attribute(0x4F)),
            (json!("0x4f"), SavedColor::Attribute(0x4F)),
            // An attribute that a name draws resolves to the name.
            (json!("1E"), SavedColor::Named(MarkColor::Yellow)),
        ] {
            let resolved = request(color.clone()).unwrap();
            assert_eq!(resolved, Command::SetAnnotationColor(expected), "{color}");
            let encoded = serde_json::to_value(resolved.request().unwrap()).unwrap();
            let text = if let SavedColor::Named(name) = expected {
                name.name().to_owned()
            } else {
                "4F".to_owned()
            };
            assert_eq!(encoded["arguments"]["color"], json!(text));
        }
        for color in [
            json!("purple"),
            json!("4"),
            json!("100"),
            json!(0x4F),
            json!("G0"),
        ] {
            assert_eq!(
                request(color.clone()).unwrap_err(),
                CommandRequestError::InvalidArgument {
                    name: "color",
                    kind: "mark-color",
                },
                "{color}",
            );
        }
    }

    #[test]
    fn assembly_replay_rejects_malformed_patch_arguments() {
        let valid = json!({
            "offset": "0x100000000", "address": "0x140000000", "span": 4,
            "mode": "aarch64", "encoding": [0x1f, 0x20, 3, 0xd5],
            "padding": "nop", "original_sha256": vec![0_u8; 32],
        });
        for (field, invalid) in [
            ("encoding", json!(vec![0_u8; 16])),
            ("encoding", json!([0x90])),
            ("original_sha256", json!(vec![0_u8; 31])),
            ("span", json!(crate::MAX_EDIT_BYTES + 1)),
            ("span", json!(5)),
            ("address", json!("0x140000001")),
            ("mode", json!("thumb")),
        ] {
            let mut patch = valid.clone();
            patch[field] = invalid;
            let arguments = Map::from_iter([("patch".into(), patch)]);
            assert_eq!(
                resolve_command("edit.replay-assembly", &arguments).unwrap_err(),
                CommandRequestError::InvalidArgument {
                    name: "patch",
                    kind: "reviewed-assembly-patch",
                },
                "{field}",
            );
        }
    }

    #[test]
    fn view_effects_report_context_without_changing_the_document() {
        let mut editor = Editor::new(Document::new(MemorySource::new(b"ABCD".to_vec())), false);
        let args = Map::new();
        for (id, reason) in [
            ("text.toggle-wrap", "Available in Text view"),
            ("analysis.cycle-x86-width", "Available in Code view"),
            ("analysis.toggle-x86-arm", "Available in Decode view"),
        ] {
            assert!(matches!(
                editor.dispatch_named(id, &args),
                Err(NamedCommandError::Execution(Error::Unavailable(actual))) if actual == reason
            ));
        }
        assert_eq!(
            editor.dispatch_named("search.open", &args).unwrap(),
            Effect::ViewControl(ViewControl::Search)
        );
        editor.dispatch(Command::BeginEdit).unwrap();
        assert!(matches!(
            editor.dispatch_named("navigate.open-goto", &args),
            Err(NamedCommandError::Execution(Error::Unavailable(
                "Finish the edit transaction first"
            )))
        ));
        assert_eq!(
            editor.dispatch_named("edit.open-insert", &args).unwrap(),
            Effect::ViewControl(ViewControl::Insert)
        );
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn validates_types_and_ranges_without_applying_commands() {
        let mut editor = Editor::new(Document::new(MemorySource::new(b"ABCD".to_vec())), true);
        for (id, args, error) in [
            (
                "edit.write-byte",
                json!({"byte": 256}),
                CommandRequestError::InvalidArgument {
                    name: "byte",
                    kind: "u8",
                },
            ),
            (
                "navigate.goto",
                json!({}),
                CommandRequestError::MissingArgument("offset"),
            ),
            (
                "edit.discard",
                json!({"offset": 0}),
                CommandRequestError::UnexpectedArgument("offset".into()),
            ),
        ] {
            assert!(matches!(
                editor.dispatch_named(id, args.as_object().unwrap()),
                Err(NamedCommandError::Request(got)) if got == error
            ));
        }
        assert!(matches!(
            editor.dispatch_named("edit.begin", &Map::new()),
            Err(NamedCommandError::Execution(Error::ReadOnly))
        ));
        assert_eq!(editor.cursor(), FileOffset::new(0));
        assert_eq!(editor.document().generation(), 0);
        assert!(!editor.document().is_dirty());

        for value in [
            json!(u64::MAX),
            json!("18446744073709551615"),
            json!("0xffffffffffffffff"),
        ] {
            assert_eq!(
                resolve_command(
                    "navigate.goto",
                    json!({"offset":value}).as_object().unwrap()
                ),
                Ok(Command::Goto(FileOffset::new(u64::MAX)))
            );
        }
        assert!(
            resolve_command(
                "navigate.goto",
                json!({"offset": 123.5}).as_object().unwrap()
            )
            .is_err()
        );
        assert_eq!(
            resolve_command("analysis.set-endian", &Map::new()),
            Ok(Command::SetEndian(None))
        );
        assert_eq!(
            resolve_command(
                "analysis.set-arm-revision",
                json!({"revision": "armv6t2"}).as_object().unwrap()
            ),
            Ok(Command::SetArmRevision(Some(ArmRevision::V6T2)))
        );
    }
}
