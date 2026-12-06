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
    Integer,
    Extensions,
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
        "edit.toggle-insert"
        | "edit.write-character"
        | "edit.insert-fill"
        | "edit.delete-bytes"
        | "edit.truncate"
        | "block.delete"
        | "block.copy"
        | "block.move"
        | "block.import" => Unsupported("Browser editing supports fixed-length overwrites only."),
        "block.fill" => Unsupported("Direct block fill is unavailable in the browser."),
        "crypt.block" | "crypt.value" | "crypt.settings" => {
            Unsupported("Crypt forms use the native terminal editor.")
        }
        "navigate.string" | "analysis.string-references" | "tools.strings" => {
            Unsupported("The browser does not collect strings.")
        }
        "block.export"
        | "block.print"
        | "patch.review"
        | "repair.pe-checksum"
        | "patch.export"
        | "tools.calculator"
        | "view.open-display-base"
        | "navigate.offset-table"
        | "navigate.offset-absolute"
        | "navigate.offset-relative" => Unsupported("This command needs a native dialog."),
        "navigate.hex-eof" => Unsupported("The browser Hex view has no end-of-file caret."),
        "navigate.text-eof" => Unsupported("The browser Text view has no end-of-file row."),
        "view.help" => Unsupported("Use the browser Help control."),
        "view.choose-mode" => Unsupported("Use the browser mode control or view.set-mode."),
        "navigate.open-goto" => Unsupported("Use the browser Goto control or navigate.goto."),
        "search.open" => Unsupported("Use the browser Search control."),
        "search.repeat" => Unsupported("Run a new search from the browser Search control."),
        "search.reverse-direction" => {
            Unsupported("Choose the direction in the browser Search control.")
        }
        "search.different-byte" => Unsupported("Different-byte search needs the native editor."),
        "analysis.open-header" | "analysis.choose-profile" | "analysis.cycle-x86-width" => {
            Unsupported("This command needs the native analysis controls.")
        }
        "analysis.narrow-opcode-column"
        | "analysis.widen-opcode-column"
        | "analysis.toggle-import-names"
        | "analysis.toggle-ne-ordinals" => {
            Unsupported("The browser uses its own Decode presentation.")
        }
        "edit.open-insert" => Unsupported("Browser editing supports fixed-length overwrites only."),
        "view.quit" => Unsupported("Close the browser tab to leave this session."),
        "text.toggle-wrap"
        | "text.choose-line-feed"
        | "text.choose-table"
        | "text.choose-encoding"
        | "text.toggle-tabs" => Unsupported("The browser uses its own Text presentation."),
        "view.toggle-file-offsets" => Unsupported("The browser has no address display toggle."),
        "file.save-state" => Unsupported("Session state files use the native terminal editor."),
        "file.history"
        | "file.next-recent"
        | "file.arguments"
        | "file.previous-argument"
        | "file.next-argument"
        | "file.reload"
        | "file.reread"
        | "file.close" => Unsupported("Use the browser picker to select a local file."),
        "edit.begin"
        | "edit.discard"
        | "edit.write-byte"
        | "edit.restore-byte"
        | "edit.restore-previous-byte"
        | "edit.restore-previous-byte-with-high-digit"
        | "edit.undo"
        | "edit.redo"
        | "edit.write-integer"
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
        | "analysis.set-arm-revision"
        | "analysis.set-endian"
        | "analysis.set-raw-base"
        | "analysis.set-dos-com"
        | "view.set-display-base"
        | "analysis.set-raw"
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
