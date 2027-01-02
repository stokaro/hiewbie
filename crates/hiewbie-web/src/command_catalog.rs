//! Map portable command capabilities to the browser's local-file adapter.

use hiewbie_core::{
    COMMAND_SCHEMA_VERSION, COMMANDS, CommandExample, CommandInfo, command_example,
};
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
    CodeRow,
    Strings,
    Extensions,
    Help,
    Search,
    FileSetSearch,
    FileSetReplace,
    RepeatSearch,
    CountMatches,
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
    CopyBlock,
    Addresses,
    Macro,
    FileInformation,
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
        "block.fill" | "block.fill-random" => Editor,
        "block.import" => BlockImport,
        "crypt.block" | "crypt.value" | "crypt.settings" => Crypt,
        "tools.strings" => Strings,
        "navigate.string" | "analysis.string-references" => Editor,
        "block.export" => BlockExport,
        "block.print" => Unsupported("Formatted block printing uses the native editor."),
        "patch.review" | "patch.export" => Patches,
        "patch.import" => Unsupported("The browser editor exports patches only."),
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
        "block.copy-bytes" | "block.copy-text" => CopyBlock,
        "navigate.show-addresses" => Addresses,
        "search.open" => Search,
        "search.open-16-bytes" | "search.open-48-bytes" => {
            Unsupported("Open Search and enter the bytes in Hex.")
        }
        "search.files" => FileSetSearch,
        "search.replace" => FileSetReplace,
        "search.repeat" => RepeatSearch,
        "search.count" => CountMatches,
        "search.reverse-direction" => ReverseSearch,
        "search.different-byte" => DifferentByteSearch,
        "analysis.open-header"
        | "analysis.choose-profile"
        | "analysis.cycle-x86-width"
        | "analysis.toggle-x86-arm" => Analysis,
        "analysis.show-row" => CodeRow,
        "analysis.narrow-opcode-column"
        | "analysis.widen-opcode-column"
        | "analysis.toggle-import-names"
        | "analysis.toggle-ne-ordinals" => {
            Unsupported("The browser uses its own Decode presentation.")
        }
        "file.compare" => Unsupported("The browser editor compares no files."),
        "session.share" => Unsupported("A page cannot wait for a program of this computer."),
        "edit.paste-dump" | "edit.paste-numbers" => {
            Unsupported("The browser editor pastes a list of bytes only.")
        }
        "view.highlight-code" => Unsupported("The browser editor has no highlight in Decode."),
        "analysis.open-address-map" => Unsupported(
            "The browser switches banks with analysis.select-bank in Advanced commands.",
        ),
        "view.quit" => Unsupported("Close the browser tab to leave this session."),
        "text.toggle-wrap"
        | "text.choose-line-feed"
        | "text.choose-table"
        | "text.choose-encoding"
        | "text.toggle-tabs" => TextOptions,
        "view.hiew-changes" => Unsupported("The documentation of the browser editor has the list."),
        "view.toggle-alert-sound" => Unsupported("The browser editor makes no sounds."),
        "edit.restore-first-value" | "file.forget-saved-edits" => {
            Unsupported("The browser editor keeps no values from before saved edits.")
        }
        "text.show-ruler" | "text.show-screen-ruler" => {
            Unsupported("The browser has no Text column ruler.")
        }
        "view.toggle-hex-width" | "view.align-hex-row" => {
            Unsupported("The browser fits its Hex rows to the page.")
        }
        "block.shift-back" | "block.shift-forward" => {
            Unsupported("Use block.shift with a byte count in Advanced commands.")
        }
        "file.save-state" => Unsupported("Session state files use the native terminal editor."),
        "file.information" => FileInformation,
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
        | "edit.append-hex-byte"
        | "edit.write-hex-word"
        | "edit.restore-hex-word"
        | "edit.xor-pattern"
        | "edit.restore-byte"
        | "edit.restore-previous-byte"
        | "edit.restore-previous-byte-with-high-digit"
        | "edit.undo"
        | "edit.redo"
        | "edit.write-integer"
        | "edit.put-integer"
        | "edit.write-header-field"
        | "edit.replay-assembly"
        | "edit.nop-instruction"
        | "block.toggle"
        | "block.clear"
        | "block.select-all"
        | "block.select-file-range"
        | "block.resize"
        | "block.shift"
        | "block.goto-boundary"
        | "extensions.run"
        | "bookmark.store"
        | "bookmark.recall"
        | "bookmark.select"
        | "bookmark.delete"
        | "bookmark.clear"
        | "navigate.move"
        | "navigate.goto"
        | "navigate.rows"
        | "navigate.row-start"
        | "navigate.row-end"
        | "navigate.text-rows"
        | "navigate.screen"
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
        | "navigate.interrupted-search"
        | "navigate.symbol"
        | "navigate.symbol-record"
        | "navigate.structure-target"
        | "navigate.structure-decode"
        | "navigate.structure-hex"
        | "navigate.structure-record"
        | "navigate.instruction-relocation"
        | "analysis.select-slice"
        | "analysis.set-architecture"
        | "analysis.set-address-map"
        | "analysis.set-format-view"
        | "analysis.set-pixel-view"
        | "analysis.select-bank"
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
        | "navigate.forward"
        | "analysis.instruction-relocations"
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
    #[serde(skip_serializing_if = "Option::is_none")]
    example: Option<&'static CommandExample>,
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
                example: command_example(info.id),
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

    #[test]
    fn command_routes_match_the_native_and_browser_inventories() {
        use hiewbie_core::CommandExecution;
        use std::{collections::BTreeSet, fmt::Write, path::Path};

        let native = include_str!("../../../docs/reference/native-document-functions.md");
        let mut output = String::from(
            "# Command routes\n\n\
            Generated by `command_routes_match_the_native_and_browser_inventories`.\n\n\
            In the document, use Ctrl+/ then Tab, select the function layer and press Enter.\n\
            Ctrl+/ then / opens the native ID catalog. A dash means no document function key\n\
            in the [tested states](native-document-functions.md). Check that table for the\n\
            exact mode, arguments, compound shortcuts and restrictions.\n\n\
            [Dialog functions](native-dialog-functions.md) belong to their active dialog.\n\
            Use Ctrl+G then Space on the selected row. The [command guide](../commands.md)\n\
            lists chooser, recovery and modifier alternatives. Native prompt actions for\n\
            Fill, Copy, Move, XOR and the byte table are local to the current editor.\n\n\
            In the browser, open Tools → Advanced commands and select the ID. The last column\n\
            gives the browser adapter or its unavailable reason. A panel can expose several\n\
            operations. Editor commands use the shared schema. Frontend operations require an\n\
            interactive adapter. Plugin contributions depend on the loaded modules.\n",
        );
        let mut commands = COMMANDS.iter().collect::<Vec<_>>();
        commands.sort_by_key(|command| command.id);
        for execution in [CommandExecution::Editor, CommandExecution::Frontend] {
            writeln!(output, "\n## {execution:?} commands\n\n| ID | Native function keys | Browser |\n| --- | --- | --- |").unwrap();
            for info in commands.iter().filter(|info| info.execution == execution) {
                let id = format!("`{}`", info.id);
                let mut keys = BTreeSet::new();
                for row in native
                    .lines()
                    .filter(|line| line.starts_with("| ") && line.contains(&id))
                {
                    let cells = row
                        .trim_matches('|')
                        .trim()
                        .split(" | ")
                        .collect::<Vec<_>>();
                    keys.insert(match cells.as_slice() {
                        [key, _, _, _, _, _, _] => *key,
                        [_, key, _] => *key,
                        _ => panic!("unexpected document binding {row}"),
                    });
                }
                let keys = if keys.is_empty() {
                    "—".to_owned()
                } else {
                    keys.into_iter().collect::<Vec<_>>().join(", ")
                };
                let policy = serde_json::to_value(support(info.id)).unwrap();
                let route = policy["reason"]
                    .as_str()
                    .unwrap_or_else(|| policy["browser"].as_str().unwrap());
                writeln!(output, "| {id} | {keys} | {route} |").unwrap();
            }
        }
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/reference/command-routes.md");
        if std::env::var_os("HIEWBIE_UPDATE_COMMAND_ROUTES").as_deref() == Some("1".as_ref()) {
            std::fs::write(path, output).unwrap();
        } else {
            assert_eq!(
                std::fs::read_to_string(path).unwrap(),
                output,
                "review updated routes with HIEWBIE_UPDATE_COMMAND_ROUTES=1"
            );
        }
    }
}
