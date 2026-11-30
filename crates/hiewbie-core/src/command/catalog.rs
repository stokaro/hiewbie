//! Versioned descriptions and argument decoding for stable semantic commands.

use std::fmt;
use std::num::NonZeroU8;

use serde::Serialize;
use serde_json::{Map, Value};

use super::{
    BlockBoundary, BlockPattern, BlockPlacement, BlockTransfer, BookmarkCommand, BookmarkViewport,
    ByteSource, Command, DecodeMode, DisplayBaseRequest, DosAddress, Editor, Effect, Endian, Error,
    FileNavigation, FileOffset, FileRange, IntegerEditor, IntegerTarget, IntegerWidth, Operation,
    StructureRef, ViewMode, VirtualAddress,
};
use crate::MAX_BLOCK_PATTERN_BYTES;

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
    pub description: &'static str,
    pub execution: CommandExecution,
    pub arguments: &'static [ArgumentInfo],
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
}

impl Argument for bool {
    const KIND: &'static str = "boolean";

    fn decode(value: &Value) -> Option<Self> {
        value.as_bool()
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
}

impl Argument for FileOffset {
    const KIND: &'static str = "file-offset";

    fn decode(value: &Value) -> Option<Self> {
        u64::decode(value).map(Self::new)
    }
}

impl Argument for VirtualAddress {
    const KIND: &'static str = "virtual-address";

    fn decode(value: &Value) -> Option<Self> {
        u64::decode(value).map(Self::new)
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
}

impl Argument for DisplayBaseRequest {
    const KIND: &'static str = "display-base-expression";

    fn decode(value: &Value) -> Option<Self> {
        Self::parse(value.as_str()?).ok()
    }
}

macro_rules! choices {
    ($name:ty, $kind:literal, {$($text:literal => $value:expr),+ $(,)?}) => {
        impl Argument for $name {
            const KIND: &'static str = $kind;
            const CHOICES: &'static [&'static str] = &[$($text),+];

            fn decode(value: &Value) -> Option<Self> {
                match value.as_str()? {
                    $($text => Some($value),)+
                    _ => None,
                }
            }
        }
    };
}

choices!(ViewMode, "view-mode", {
    "text" => ViewMode::Text, "hex" => ViewMode::Hex, "code" => ViewMode::Code,
});
choices!(DecodeMode, "decode-mode", {
    "x86-16" => DecodeMode::X86_16, "x86-32" => DecodeMode::X86_32,
    "x86-64" => DecodeMode::X86_64, "arm" => DecodeMode::Arm,
    "thumb" => DecodeMode::Thumb, "aarch64" => DecodeMode::Aarch64,
});
choices!(Endian, "endian", {"little" => Endian::Little, "big" => Endian::Big});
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
choices!(IntegerWidth, "integer-width", {
    "byte" => IntegerWidth::Byte, "word" => IntegerWidth::Word,
    "dword" => IntegerWidth::Dword, "qword" => IntegerWidth::Qword,
});

macro_rules! command_catalog {
    ($($pattern:pat => $id:literal, $description:literal, $execution:ident,
       [$($name:ident: $type:ty),*] => $command:expr;)+) => {
        /// Stable semantic command catalog, independent of frontend shortcuts.
        pub const COMMANDS: &[CommandInfo] = &[$(
            CommandInfo {
                id: $id,
                description: $description,
                execution: CommandExecution::$execution,
                arguments: &[$(argument::<$type>(stringify!($name))),*],
            },
        )+];

        impl Command {
            /// Persistent command identity, independent of a frontend's physical keys.
            #[must_use]
            pub const fn id(&self) -> &'static str {
                match self {$($pattern => $id,)+}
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
    Command::OpenExtensions => "extensions.open", "Open the portable extension catalog", Frontend,
        [] => Command::OpenExtensions;
    Command::RunExtension(_) => "extensions.run", "Run a validated portable extension operation", Editor,
        [operation: Operation] => Command::RunExtension(operation);
    Command::GotoSymbol(_) => "navigate.symbol", "Follow a file-backed symbol definition or import pointer slot", Editor,
        [index: usize] => Command::GotoSymbol(index);
    Command::GotoSymbolRecord(_) => "navigate.symbol-record", "Follow the backing metadata record for a symbol", Editor,
        [index: usize] => Command::GotoSymbolRecord(index);
    Command::BeginEdit => "edit.begin", "Begin a pending byte edit transaction", Editor,
        [] => Command::BeginEdit;
    Command::DiscardEdit => "edit.discard", "Discard pending edits and leave edit mode", Editor,
        [] => Command::DiscardEdit;
    Command::WriteByte(_) => "edit.write-byte", "Write a byte using the current input mode and advance", Editor,
        [byte: u8] => Command::WriteByte(byte);
    Command::ToggleInsert => "edit.toggle-insert", "Switch between overwrite and insertion in Hex edit or block placement", Editor,
        [] => Command::ToggleInsert;
    Command::InsertFill { .. } => "edit.insert-fill", "Stage a run of bytes at the cursor", Editor,
        [length: u64, byte: u8] => Command::InsertFill { length, byte };
    Command::DeleteBytes(_) => "edit.delete-bytes", "Stage deletion of a checked byte range at the cursor", Editor,
        [length: u64] => Command::DeleteBytes(length);
    Command::Truncate => "edit.truncate", "Stage a new file length equal to the cursor", Editor,
        [] => Command::Truncate;
    Command::DeleteBlock => "block.delete", "Stage deletion of the fixed block and enter edit mode", Editor,
        [] => Command::DeleteBlock;
    Command::TransferBlock { transfer: BlockTransfer::Copy, .. } => "block.copy", "Copy the fixed block to the cursor using explicit placement", Editor,
        [placement: BlockPlacement] => Command::TransferBlock { transfer: BlockTransfer::Copy, placement };
    Command::TransferBlock { transfer: BlockTransfer::Move, .. } => "block.move", "Move the fixed block to the cursor using explicit placement", Editor,
        [placement: BlockPlacement] => Command::TransferBlock { transfer: BlockTransfer::Move, placement };
    Command::OpenAssembly => "edit.open-assembly", "Open the assembler at the current Code edit address", Frontend,
        [] => Command::OpenAssembly;
    Command::NopInstruction => "edit.nop-instruction", "Replace the current instruction with architecture-appropriate NOPs", Editor,
        [] => Command::NopInstruction;
    Command::OpenIntegerEdit(_) => "edit.open-integer", "Read the selected numeric field and open its editor", Frontend,
        [editor: IntegerEditor] => Command::OpenIntegerEdit(editor);
    Command::WriteInteger { .. } => "edit.write-integer", "Overwrite a checked fixed-width integer as one edit", Editor,
        [offset: FileOffset, width: IntegerWidth, order: Endian, value: u64] => Command::WriteInteger { target: IntegerTarget { offset, width, order }, value };
    Command::RestoreByte => "edit.restore-byte", "Restore the source byte under the cursor without moving", Editor,
        [] => Command::RestoreByte;
    Command::RestorePreviousByte => "edit.restore-previous-byte", "Restore the previous source byte and move back to it", Editor,
        [] => Command::RestorePreviousByte;
    Command::Undo => "edit.undo", "Undo one pending byte edit", Editor,
        [] => Command::Undo;
    Command::Redo => "edit.redo", "Redo one pending byte edit", Editor,
        [] => Command::Redo;
    Command::ToggleBlock => "block.toggle", "Start, finish, or clear a block mark at the file cursor", Editor,
        [] => Command::ToggleBlock;
    Command::ClearBlock => "block.clear", "Clear the current block mark", Editor,
        [] => Command::ClearBlock;
    Command::SelectWholeBlock => "block.select-all", "Mark the entire nonempty file", Editor,
        [] => Command::SelectWholeBlock;
    Command::ResizeBlock => "block.resize", "Set the active endpoint of the current block to the cursor", Editor,
        [] => Command::ResizeBlock;
    Command::GotoBlockBoundary(_) => "block.goto-boundary", "Go to the first or last selected byte", Editor,
        [boundary: BlockBoundary] => Command::GotoBlockBoundary(boundary);
    Command::FillBlock(_) => "block.fill", "Check and stage a repeated pattern over the completed block", Editor,
        [pattern: BlockPattern] => Command::FillBlock(pattern);
    Command::ExportBlock => "block.export", "Request platform export of the fixed file range", Frontend,
        [] => Command::ExportBlock;
    Command::OpenBlockImport => "block.import", "Request a file range to import at the current position", Frontend,
        [] => Command::OpenBlockImport;
    Command::OpenStrings => "tools.strings", "Open bounded string collection in the current document", Frontend,
        [] => Command::OpenStrings;
    Command::GotoString(_) => "navigate.string", "Go to a result on the current string page", Editor,
        [index: usize] => Command::GotoString(index);
    Command::FindStringReferences(_) => "analysis.string-references", "Find references to the address of a current string result", Editor,
        [index: usize] => Command::FindStringReferences(index);
    Command::ExportScreen => "view.export-screen", "Request a snapshot of the rendered view", Frontend,
        [] => Command::ExportScreen;
    Command::PreviewPeChecksum => "repair.pe-checksum", "Preview a PE image checksum update", Frontend,
        [] => Command::PreviewPeChecksum;
    Command::ReviewPatches => "patch.review", "Review original and current ranges of pending document changes", Frontend,
        [] => Command::ReviewPatches;
    Command::ExportPatch => "patch.export", "Request a reproducible patch export without saving the source", Frontend,
        [] => Command::ExportPatch;
    Command::OpenCalculator => "tools.calculator", "Open the read-only 64-bit calculator: wrapping/checked arithmetic and :le/:be value reads", Frontend,
        [] => Command::OpenCalculator;
    Command::Bookmark(BookmarkCommand::Store(_)) => "bookmark.store", "Store the current view position", Editor,
        [top: FileOffset, column: u16] => Command::Bookmark(BookmarkCommand::Store(BookmarkViewport { top, column }));
    Command::Bookmark(BookmarkCommand::Recall) => "bookmark.recall", "Restore the active bookmark in the current view", Editor,
        [] => Command::Bookmark(BookmarkCommand::Recall);
    Command::Bookmark(BookmarkCommand::Select(_)) => "bookmark.select", "Select and restore a numbered bookmark in the current view", Editor,
        [slot: NonZeroU8] => Command::Bookmark(BookmarkCommand::Select(slot.get()));
    Command::Bookmark(BookmarkCommand::Delete) => "bookmark.delete", "Delete the active bookmark from the current view", Editor,
        [] => Command::Bookmark(BookmarkCommand::Delete);
    Command::Bookmark(BookmarkCommand::Clear) => "bookmark.clear", "Clear bookmarks in all views of the current document", Editor,
        [] => Command::Bookmark(BookmarkCommand::Clear);
    Command::Move(_) => "navigate.move", "Move by a signed byte count, clamped to the document", Editor,
        [delta: i64] => Command::Move(delta);
    Command::Goto(_) => "navigate.goto", "Move to a raw file offset, clamped to the document", Editor,
        [offset: FileOffset] => Command::Goto(offset);
    Command::GotoDotted(_) => "navigate.dotted", "Resolve a PE section-local value or an absolute mapped address", Editor,
        [address: u64] => Command::GotoDotted(address);
    Command::GotoDos(_) => "navigate.dos", "Go to file-backed bytes at a DOS load-relative segment:offset", Editor,
        [segment: u16, offset: u16] => Command::GotoDos(DosAddress { segment, offset });
    Command::GotoVirtual(_) => "navigate.virtual", "Translate an absolute virtual address to file bytes", Editor,
        [address: VirtualAddress] => Command::GotoVirtual(address);
    Command::GotoEntry => "navigate.entry", "Go to the selected image's file-backed entry point", Editor,
        [] => Command::GotoEntry;
    Command::GotoRegion(_) => "navigate.region", "Go to a selected file-backed section or segment", Editor,
        [index: usize] => Command::GotoRegion(index);
    Command::GotoFileTarget(_) => "navigate.file-target", "Visit a checked file offset and keep the view origin", Editor,
        [offset: FileOffset] => Command::GotoFileTarget(offset);
    Command::GotoLastSearchHit => "navigate.last-search-hit", "Go to the last recorded byte search match", Editor,
        [] => Command::GotoLastSearchHit;
    Command::GotoStructure(_) => "navigate.structure-target", "Follow a checked metadata target in the current image generation", Editor,
        [generation: u64, slice_offset: FileOffset, slice_length: u64, selected_slice: Option<usize>, index: usize] => Command::GotoStructure(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::GotoStructureRecord(_) => "navigate.structure-record", "Go to the exact backing bytes of a metadata record", Editor,
        [generation: u64, slice_offset: FileOffset, slice_length: u64, selected_slice: Option<usize>, index: usize] => Command::GotoStructureRecord(StructureRef { generation, slice: FileRange { offset: slice_offset, len: slice_length }, selected_slice, index });
    Command::SelectSlice(_) => "analysis.select-slice", "Select a universal Mach-O image independently of host CPU", Editor,
        [index: usize] => Command::SelectSlice(index);
    Command::SetDecodeMode(_) => "analysis.set-architecture", "Select an instruction architecture or restore automatic inference", Editor,
        [mode: Option<DecodeMode>] => Command::SetDecodeMode(mode);
    Command::SetEndian(_) => "analysis.set-endian", "Override instruction byte order or restore the declared order", Editor,
        [order: Option<Endian>] => Command::SetEndian(order);
    Command::OpenDisplayBase => "view.open-display-base", "Open the presentation base prompt in Hex or Code view", Frontend,
        [] => Command::OpenDisplayBase;
    Command::SetDisplayBase(_) => "view.set-display-base", "Apply a signed presentation base or anchor the current address at a target", Editor,
        [expression: DisplayBaseRequest] => Command::SetDisplayBase(expression);
    Command::SetRawBase(_) => "analysis.set-raw-base", "Select raw interpretation with an explicit virtual base", Editor,
        [address: VirtualAddress] => Command::SetRawBase(address);
    Command::SetRaw(_) => "analysis.set-raw", "Select raw interpretation or restore executable detection", Editor,
        [raw: bool] => Command::SetRaw(raw);
    Command::FindReferences => "analysis.find-references", "Find the first x86 reference to the cursor address", Editor,
        [] => Command::FindReferences;
    Command::NextReference => "analysis.next-reference", "Continue the current x86 reference search", Editor,
        [] => Command::NextReference;
    Command::ToggleReferenceAlignment => "analysis.toggle-reference-alignment", "Toggle between instruction and byte alignment for reference searches", Editor,
        [] => Command::ToggleReferenceAlignment;
    Command::FollowBranch(_) => "navigate.follow-branch", "Follow a numbered direct destination from freshly decoded bytes", Editor,
        [index: usize] => Command::FollowBranch(index);
    Command::ReturnBranch => "navigate.return-branch", "Restore the position before a branch or cycle through reference hits", Editor,
        [] => Command::ReturnBranch;
    Command::ReturnNavigation => "navigate.return", "Return from the latest available view navigation", Editor,
        [] => Command::ReturnNavigation;
    Command::MoveCode(_) => "navigate.code", "Advance decoded instructions or retrace visited boundaries", Editor,
        [delta: i32] => Command::MoveCode(delta);
    Command::ResyncCode => "analysis.resynchronize", "Restart decoding at the current file offset", Editor,
        [] => Command::ResyncCode;
    Command::SetMode(_) => "view.set-mode", "Select the Hex, Text, or Code view", Editor,
        [mode: ViewMode] => Command::SetMode(mode);
    Command::CycleMode => "view.cycle-mode", "Cycle through Text, Hex, and Code views", Editor,
        [] => Command::CycleMode;
    Command::BrowseFiles => "file.browse", "Open the file selection dialog from view mode", Frontend,
        [] => Command::BrowseFiles;
    Command::FileNavigation(FileNavigation::History) => "file.history", "List visited files and their last positions", Frontend,
        [] => Command::FileNavigation(FileNavigation::History);
    Command::FileNavigation(FileNavigation::NextRecent) => "file.next-recent", "Cycle to the next visited file", Frontend,
        [] => Command::FileNavigation(FileNavigation::NextRecent);
    Command::FileNavigation(FileNavigation::Arguments) => "file.arguments", "List files provided on the command line", Frontend,
        [] => Command::FileNavigation(FileNavigation::Arguments);
    Command::FileNavigation(FileNavigation::PreviousArgument) => "file.previous-argument", "Open the previous command-line file", Frontend,
        [] => Command::FileNavigation(FileNavigation::PreviousArgument);
    Command::FileNavigation(FileNavigation::NextArgument) => "file.next-argument", "Open the next command-line file", Frontend,
        [] => Command::FileNavigation(FileNavigation::NextArgument);
    Command::Save => "file.save", "Request persistence of the active edit transaction", Frontend,
        [] => Command::Save;
    Command::SaveCopy => "file.save-copy", "Request a new file containing the current logical bytes", Frontend,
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
                            "boolean" => json!(false),
                            "byte-pattern" => json!([0x90]),
                            "display-base-expression" => json!("*0x100"),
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
        }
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
    }
}
