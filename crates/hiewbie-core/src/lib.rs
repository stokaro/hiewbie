//! Portable documents, executable metadata, instruction decoding, and commands.
//!
//! This crate uses bounded random access and has no filesystem or terminal
//! dependency. Native and browser adapters implement [`ByteSource`] and own
//! persistence. Editing is overwrite-only; interpretation always reads the same
//! logical bytes and never executes inspected code.

mod aarch64_prefetch;
mod aarch64_system;
pub mod address_map;
mod analysis;
pub mod annotations;
pub mod assembly;
mod block;
mod bookmark;
pub mod calculator;
pub mod capabilities;
pub mod codepage;
mod command;
pub mod compare;
pub mod device;
mod display_base;
mod document;
pub mod encoding;
mod error;
pub mod extension_screen;
pub mod extensions;
mod file_text;
pub mod format_view;
pub mod formats;
pub mod hex_dump;
mod hex_layout;
mod hex_replacement;
pub mod hex_text;
pub mod instructions;
mod jump_table;
pub mod listing;
pub mod magic;
mod navigation;
pub mod number_text;
mod offset;
pub mod pixels;
pub mod raw_detection;
mod reference_list;
mod references;
pub mod screen;
mod search;
pub mod strings;
pub mod summary;
pub mod symbols;
pub mod transform;
pub mod translation;
pub mod wildcard;

pub use analysis::{
    BranchLink, CodeRow, DecodeContext, LoadedValue, MAX_CODE_ROWS, MAX_NAVIGATION_HISTORY,
    PointerKey,
};
pub use block::{
    BlockBoundary, BlockFillProgress, BlockPattern, BlockPlacement, BlockSelection, BlockTransfer,
    MAX_BLOCK_PATTERN_BYTES,
};
pub use bookmark::{BOOKMARK_SLOTS, BookmarkCommand, BookmarkMark, BookmarkViewport, Bookmarks};
pub use command::{
    AnalysisPreparation, ArgumentInfo, AssemblyPadding, AssemblyPatch, AssemblyReplay,
    AssemblySpan, BlockImportPlan, COMMAND_SCHEMA_VERSION, COMMANDS, CodeComment, CodeName,
    CodeNameSource, CodeNames, CodePage, Command, CommandExample, CommandExecution, CommandInfo,
    CommandRequest, CommandRequestError, CommandScript, CursorOffsetMenu, CursorOffsetTarget,
    Editor, Effect, EncodedCharacter, ExampleStep, ExtensionFindingActions, ExtensionMark,
    FileLayoutSnapshot, FileName, FileNameKind, FileNavigation, FileVisitState, HeaderFieldTarget,
    Inspector, InspectorSpace, InstructionRelocation, InstructionRelocations, IntegerEditor,
    IntegerTarget, IntegerWidth, LastPass, MAX_SCRIPT_BYTES, MacroPasses, NO_REFERENCE_SEARCH,
    NO_SUCH_NAME, NamedCommandError, PausedRecording, PeChecksumProgress, PeChecksumProposal,
    PeChecksumRun, PlaybackOptions, PlaybackStart, PointerName, PointerNameSource, RowKey,
    STALE_NAME, ScriptPlayback, ScriptStep, SearchSeed, SlotOnly, TaskMatch, TaskText, TextEntry,
    ViewControl, ViewMode, command_example, command_info, order_answers, resolve_command,
};
pub use command::{MemberOrigin, TransformAction};
pub use display_base::{DisplayBase, DisplayBaseRequest};
pub use document::patch;
pub use document::{
    ByteSource, Document, DocumentRevision, EditSnapshot, LiteralReplacement, MAX_EDIT_BYTES,
    MAX_HISTORY_BYTES, MAX_HISTORY_ENTRIES, MAX_ORIGINAL_BYTES, MAX_ORIGINAL_RANGES,
    MAX_PENDING_BYTES, MAX_PENDING_DELTA_BYTES, MAX_READ_BYTES, MAX_SPILL_BYTES,
    MAX_SPILL_SEGMENTS, MemorySource, Patch, SPILL_SIGNATURE, SavedEdits, SavedOriginals,
    SpillLimits, SpillReview, SpillStore,
};
pub use error::Error;
pub use file_text::{
    counted_file_text, file_text, file_text_utf16, partial_file_text, printable_text,
};
pub use hex_layout::{hex_row_bytes, hex_row_fits};
pub use hex_replacement::{HexReplacement, HexReplacementScan};
pub use jump_table::{BRANCH_LABELS, JumpTable};
pub use offset::{FileOffset, parse_dos_address, parse_goto, parse_virtual_address};
pub use patch::{MAX_PATCH_RANGES, PatchEncoder, PatchPlan, PatchProgress, PatchRange, PatchStage};
pub use reference_list::{ReferenceList, ReferenceListProgress};
pub use references::{
    ReferenceDomain, ReferenceHit, ReferenceKind, ReferenceQuery, ReferenceRelocation,
    ReferenceScope,
};
pub use search::{
    HexSearchPattern, InstructionSearchPart, InstructionSearchStep, MAX_SEARCH_PATTERN_BYTES,
    Search, SearchCase, SearchDirection, SearchProgress, SearchRepeat, SearchRequest, SearchStream,
    SelectedInstructionSearchPart, Utf16Alignment,
};

#[cfg(test)]
#[path = "../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;
#[cfg(test)]
mod analysis_tests;
#[cfg(test)]
#[path = "../../../tests/fixtures/descriptor_images.rs"]
mod descriptor_images;
#[cfg(test)]
#[path = "../../../tests/fixtures/elf_structures.rs"]
mod elf_structure_fixtures;
#[cfg(test)]
mod elf_structure_navigation_tests;
#[cfg(test)]
mod navigation_tests;
#[cfg(test)]
#[path = "../../../tests/fixtures/pe_directories.rs"]
mod pe_directory_fixture;
#[cfg(test)]
mod pe_navigation_tests;
#[cfg(test)]
mod structure_navigation_tests;
#[cfg(test)]
#[path = "../../../tests/fixtures/symbol_images.rs"]
mod symbol_fixtures;

#[cfg(test)]
#[path = "../../../tests/fixtures/coff_objects.rs"]
mod coff_objects;
#[cfg(test)]
#[path = "../../../tests/fixtures/isa_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod isa_images;
#[path = "../../../tests/fixtures/macho_dyld.rs"]
mod macho_dyld;
#[cfg(test)]
#[path = "../../../tests/fixtures/macho_images.rs"]
mod macho_fixtures;
#[cfg(test)]
#[path = "../../../tests/fixtures/macho_names.rs"]
mod macho_names;
#[cfg(test)]
#[path = "../../../tests/fixtures/netware_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod netware_images;
#[cfg(test)]
#[path = "../../../tests/fixtures/object_images.rs"]
mod object_images;
#[cfg(test)]
mod symbol_navigation_tests;
#[cfg(test)]
#[path = "../../../tests/fixtures/te_images.rs"]
mod te_fixtures;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod compressed_section_tests;
