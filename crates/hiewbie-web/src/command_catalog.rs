//! Map portable command capabilities to the browser's local-file adapter.

use hiewbie_core::{COMMAND_SCHEMA_VERSION, COMMANDS, CommandInfo};
use serde::Serialize;

#[derive(Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(tag = "browser", content = "reason", rename_all = "kebab-case")]
pub(crate) enum Support {
    Editor,
    OpenFile,
    DownloadCopy,
    DownloadScreen,
    Assembler,
    Character,
    Annotations,
    Integer,
    Structural,
    BlockTransfer,
    BlockImport,
    BlockExport,
    Patches,
    Checksum,
    Strings,
    Extensions,
    Help,
    Search,
    FileSetSearch,
    FileSetReplace,
    RepeatSearch,
    ReverseSearch,
    DifferentByteSearch,
    Calculator,
    Crypt,
    TextOptions,
    Analysis,
    OffsetTable,
    DisplayBase,
    Goto,
    CopyAddress,
    Macro,
    FileSessions,
    NextSession,
    PreviousSession,
    ReloadFile,
    CloseFile,
    Unsupported(&'static str),
}

pub(crate) fn support(id: &str) -> Support {
    use Support::*;

    match id {
        "file.browse" => OpenFile,
        "file.save" | "file.save-copy" => DownloadCopy,
        "view.export-screen" => DownloadScreen,
        "edit.open-assembly" => Assembler,
        "edit.open-integer" => Integer,
        "extensions.open" => Extensions,
        "edit.toggle-insert" | "edit.insert-fill" | "edit.delete-bytes" => Editor,
        "edit.open-insert" | "edit.truncate" | "block.delete" => Structural,
        "block.copy" | "block.move" => BlockTransfer,
        "edit.write-character" => Character,
        "block.fill" => Editor,
        "block.import" => BlockImport,
        "crypt.block" | "crypt.value" | "crypt.settings" => Crypt,
        "tools.strings" => Strings,
        "navigate.string" | "analysis.string-references" => Editor,
        "block.export" => BlockExport,
        "block.print" => Unsupported("Formatted block printing uses the native editor."),
        "patch.review" | "patch.export" => Patches,
        "repair.pe-checksum" => Checksum,
        "view.open-display-base" => DisplayBase,
        "annotations.open" | "annotations.open-text" | "annotations.open-color" => Annotations,
        "annotations.set-text"
        | "annotations.set-color"
        | "annotations.remove"
        | "annotations.retarget"
        | "annotations.goto"
        | "annotations.next-color" => Editor,
        "tools.calculator" => Calculator,
        "navigate.offset-table" | "navigate.offset-absolute" | "navigate.offset-relative" => {
            OffsetTable
        }
        "navigate.text-eof" => Unsupported("The browser Text view has no end-of-file row."),
        "view.help" => Help,
        "view.choose-mode" => Unsupported("Use the browser mode control or view.set-mode."),
        "navigate.open-goto" => Goto,
        "navigate.copy-address" => CopyAddress,
        "search.open" => Search,
        "search.files" => FileSetSearch,
        "search.replace" => FileSetReplace,
        "search.repeat" => RepeatSearch,
        "search.reverse-direction" => ReverseSearch,
        "search.different-byte" => DifferentByteSearch,
        "analysis.open-header" | "analysis.choose-profile" | "analysis.cycle-x86-width" => Analysis,
        "analysis.narrow-opcode-column"
        | "analysis.widen-opcode-column"
        | "analysis.toggle-import-names"
        | "analysis.toggle-ne-ordinals" => {
            Unsupported("The browser uses its own Decode presentation.")
        }
        "view.quit" => Unsupported("Close the browser tab to leave this session."),
        "text.toggle-wrap"
        | "text.choose-line-feed"
        | "text.choose-table"
        | "text.choose-encoding"
        | "text.toggle-tabs" => TextOptions,
        "file.save-state" => Unsupported("Session state files use the native terminal editor."),
        "file.information" => Unsupported("The browser does not tell a page these details."),
        "file.history" | "file.arguments" => FileSessions,
        "file.next-recent" | "file.next-argument" => NextSession,
        "file.previous-argument" => PreviousSession,
        "file.reload" | "file.reread" => ReloadFile,
        "file.close" => CloseFile,
        "macro.open" => Macro,
        "macro.record" => Unsupported("The browser plays macros that the native editor recorded."),
        "edit.begin"
        | "edit.discard"
        | "edit.write-byte"
        | "edit.xor-pattern"
        | "edit.restore-byte"
        | "edit.restore-previous-byte"
        | "edit.restore-previous-byte-with-high-digit"
        | "edit.undo"
        | "edit.redo"
        | "edit.write-integer"
        | "edit.write-header-field"
        | "edit.replay-assembly"
        | "edit.nop-instruction"
        | "block.toggle"
        | "block.clear"
        | "block.select-all"
        | "block.select-file-range"
        | "block.resize"
        | "block.goto-boundary"
        | "extensions.run"
        | "bookmark.store"
        | "bookmark.recall"
        | "bookmark.select"
        | "bookmark.delete"
        | "bookmark.clear"
        | "navigate.move"
        | "navigate.goto"
        | "navigate.hex-eof"
        | "navigate.virtual"
        | "navigate.dotted"
        | "navigate.pe-section-offset"
        | "navigate.follow-offset"
        | "navigate.dos"
        | "navigate.entry"
        | "navigate.region"
        | "navigate.file-target"
        | "navigate.last-search-hit"
        | "navigate.symbol"
        | "navigate.symbol-record"
        | "navigate.structure-target"
        | "navigate.structure-decode"
        | "navigate.structure-hex"
        | "navigate.structure-record"
        | "analysis.select-slice"
        | "analysis.set-architecture"
        | "analysis.set-cpu-profile"
        | "analysis.set-arm-revision"
        | "analysis.set-endian"
        | "analysis.set-raw-base"
        | "analysis.set-dos-com"
        | "view.set-display-base"
        | "analysis.set-raw"
        | "view.toggle-file-offsets"
        | "navigate.follow-branch"
        | "navigate.open-branch-slot"
        | "navigate.return-branch"
        | "navigate.return"
        | "analysis.reference-list"
        | "analysis.reference-page"
        | "analysis.close-reference-list"
        | "navigate.reference-hit"
        | "analysis.find-references"
        | "analysis.next-reference"
        | "analysis.toggle-reference-alignment"
        | "navigate.code"
        | "analysis.resynchronize"
        | "view.set-mode"
        | "view.cycle-mode" => Editor,
        _ => Unsupported("This command has no browser binding."),
    }
}

#[derive(Serialize)]
struct Entry {
    #[serde(flatten)]
    info: &'static CommandInfo,
    #[serde(flatten)]
    support: Support,
}

#[derive(Serialize)]
pub(crate) struct Catalog {
    schema_version: u32,
    commands: Vec<Entry>,
}

pub(crate) fn catalog() -> Catalog {
    Catalog {
        schema_version: COMMAND_SCHEMA_VERSION,
        commands: COMMANDS
            .iter()
            .map(|info| Entry {
                info,
                support: support(info.id),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shared_command_has_a_browser_policy() {
        for command in COMMANDS {
            assert!(
                support(command.id) != Support::Unsupported("This command has no browser binding."),
                "missing browser policy for {}",
                command.id
            );
            if command.execution == hiewbie_core::CommandExecution::Frontend {
                assert!(support(command.id) != Support::Editor);
            }
        }
        let json = serde_json::to_value(catalog()).unwrap();
        assert_eq!(json["schema_version"], COMMAND_SCHEMA_VERSION);
        assert_eq!(json["commands"].as_array().unwrap().len(), COMMANDS.len());
    }
}
