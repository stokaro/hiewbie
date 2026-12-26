use super::observe;
use super::*;
use hiewbie_core::ReferenceScope;
use hiewbie_core::annotations::name_transfer::{NameFormat, parse};
use hiewbie_core::annotations::{
    AnnotationDialog, AnnotationDomain, AnnotationText, TextAnnotation,
};

/// Independent walks; each builds its own editor.
pub(super) const WALKS: [fn(&mut String); 9] = [
    native_help_and_catalog,
    decoder_profiles,
    extension_prompts,
    save_decisions,
    search_results,
    names,
    macros,
    exports,
    references,
];

fn native_help_and_catalog(output: &mut String) {
    let mut app = ui(b"ABCD");
    key(&mut app, KeyCode::F(1));
    assert!(observe(output, &mut app, "Document Help", "H01", 0).contains("[Hex]"));
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Left);
    for layer in ["Plain", "Shift", "Ctrl", "Alt"] {
        let context = format!("Function-key menu on {layer}");
        let screen = observe(output, &mut app, &context, "H01", 0);
        assert!(
            screen.contains(&format!("{layer} function keys")),
            "{screen}"
        );
        key(&mut app, KeyCode::Right);
    }
    key(&mut app, KeyCode::Char('i'));
    assert!(observe(output, &mut app, "License panel", "H01", 0).contains("License: MIT"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('/'));
    assert!(observe(output, &mut app, "Command catalog filter", "H10", 1).contains("Filter"));
    type_text(&mut app, "unmatched-fixture-id");
    assert!(
        observe(
            output,
            &mut app,
            "Command catalog with no matches",
            "H10",
            1
        )
        .contains("No matching commands")
    );
    control(&mut app, KeyCode::Char('u'));
    type_text(&mut app, "entry point");
    screen(&mut app, 100, 30);
    key(&mut app, KeyCode::F(2));
    assert!(
        observe(output, &mut app, "Command example steps", "H10", 1).contains("navigate.entry")
    );
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::Char('u'));
    type_text(&mut app, "navigate.goto");
    key(&mut app, KeyCode::Enter);
    assert!(
        observe(output, &mut app, "Command argument input", "H10", 1).contains("offset (required)")
    );
    control(&mut app, KeyCode::Char('g'));
    assert!(
        observe(output, &mut app, "Command argument Help", "H10", 0)
            .contains("[Command arguments]")
    );
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::Char('u'));
    type_text(&mut app, r#"{"offset":"0x1"}"#);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.editor.cursor().get(), 1);
    key(&mut app, KeyCode::F(1));
    key(&mut app, KeyCode::Char('/'));
    key(&mut app, KeyCode::PageDown);
    assert!(observe(output, &mut app, "Command filter history", "H10", 0).contains("History"));
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::PageDown);
    let history = observe(output, &mut app, "Command argument history", "H10", 0);
    assert!(
        history.contains("History") && history.contains("0x1"),
        "{history}"
    );
    assert_eq!(app.editor.cursor().get(), 1);
}

fn decoder_profiles(output: &mut String) {
    let mut app = ui(b"ABCD");
    control(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Down);
    let profile = observe(output, &mut app, "Decoder profile chooser", "H21", 1);
    assert!(profile.contains("═ Decoder ═"));
    key(&mut app, KeyCode::F(1));
    let help = screen(&mut app, 100, 30);
    assert!(help.contains("[Decoder]"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(screen(&mut app, 100, 30), profile);
    control(&mut app, KeyCode::Char('g'));
    assert_eq!(screen(&mut app, 100, 30), help);
    key(&mut app, KeyCode::Enter);
    assert_eq!(screen(&mut app, 100, 30), profile);
    key(&mut app, KeyCode::Char('v'));
    assert!(
        observe(output, &mut app, "Raw base entry", "H10, H17", 1).contains("Raw virtual base")
    );
    type_text(&mut app, "4000");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Char('v'));
    key(&mut app, KeyCode::PageDown);
    assert!(observe(output, &mut app, "Raw base history", "H10, H17", 1).contains("History"));
}

fn extension_prompts(output: &mut String) {
    let mut app = ui(b"ABCD");
    control(&mut app, KeyCode::Char('n'));
    assert!(
        observe(output, &mut app, "Extensions catalog", "H24", 1)
            .contains("HEM helper is not installed")
    );
    key(&mut app, KeyCode::F(6));
    assert!(observe(output, &mut app, "Extension Info", "H24", 1).contains("Bundled with hiewbie"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(2));
    assert!(observe(output, &mut app, "Extension file entry", "H10, H24", 1).contains("Path:"));
    app.extension_path_history.remember("fixture.hxe".into());
    key(&mut app, KeyCode::PageDown);
    assert!(
        observe(output, &mut app, "Extension file history", "H10, H24", 1).contains("fixture.hxe")
    );

    // An edit extension's proposal waits for a decision.
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("int3-to-nop.hxe"),
        include_bytes!("../../../../examples/plugins/int3-to-nop/int3-to-nop.hxe"),
    )
    .unwrap();
    let mut app = ui(&[0xcc; 8]);
    key(&mut app, KeyCode::Char('*'));
    app.dispatch(Command::Goto(FileOffset::new(7)));
    key(&mut app, KeyCode::Char('*'));
    control(&mut app, KeyCode::Char('n'));
    key(&mut app, KeyCode::F(2));
    app.paste(directory.path().join("int3-to-nop.hxe").to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension());
    assert!(
        observe(output, &mut app, "Extension edit review", "H24", 1).contains("proposes changes")
    );
    app.update_held_modifiers(KeyModifiers::ALT, true);
    observe(
        output,
        &mut app,
        "Extension edit review with Alt held",
        "H24",
        1,
    );
    app.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut app, KeyCode::Esc);
    assert!(observe(output, &mut app, "Extension findings", "H24", 1).contains("3Mark"));
    // Its Info can forget the saved decisions.
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(6));
    assert!(observe(output, &mut app, "Info of a loaded extension", "H24", 1).contains("8Forget"));

    // A module asks before it sends a request. Nothing answers it here.
    std::fs::write(
        directory.path().join("known-file.hxe"),
        include_bytes!("../../../../examples/plugins/known-file/known-file.hxe"),
    )
    .unwrap();
    let mut app = ui(b"abc");
    control(&mut app, KeyCode::Char('n'));
    key(&mut app, KeyCode::F(2));
    app.paste(directory.path().join("known-file.hxe").to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension());
    assert!(observe(output, &mut app, "Extension request", "H24", 1).contains("5Allow"));
    app.update_held_modifiers(KeyModifiers::ALT, true);
    observe(
        output,
        &mut app,
        "Extension request with Alt held",
        "H24",
        1,
    );
    app.update_held_modifiers(KeyModifiers::NONE, false);

    // An analysis module's own view opens before its findings.
    std::fs::write(
        directory.path().join("mz-header.hxe"),
        include_bytes!("../../../../examples/plugins/mz-header/mz-header.hxe"),
    )
    .unwrap();
    let mut header = vec![0; 0x40];
    header[..2].copy_from_slice(b"MZ");
    let mut app = ui(&header);
    control(&mut app, KeyCode::Char('n'));
    key(&mut app, KeyCode::F(2));
    app.paste(directory.path().join("mz-header.hxe").to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension());
    assert!(observe(output, &mut app, "Extension view", "H24", 1).contains("'Tab' = findings"));

    // Output a module derived can go to a new file.
    std::fs::write(
        directory.path().join("copy-as-c.hxe"),
        include_bytes!("../../../../examples/plugins/copy-as-c/copy-as-c.hxe"),
    )
    .unwrap();
    let mut app = ui(b"ABCD");
    key(&mut app, KeyCode::Char('*'));
    app.dispatch(Command::Goto(FileOffset::new(3)));
    key(&mut app, KeyCode::Char('*'));
    control(&mut app, KeyCode::Char('n'));
    key(&mut app, KeyCode::F(2));
    app.paste(directory.path().join("copy-as-c.hxe").to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension());
    assert!(observe(output, &mut app, "Extension output", "H24", 1).contains("Output: "));
    key(&mut app, KeyCode::F(2));
    assert!(
        observe(output, &mut app, "Extension output path", "H10, H24", 1)
            .contains("A new file with ")
    );
    app.extension_output_history.remember("fixture.h".into());
    key(&mut app, KeyCode::PageDown);
    assert!(
        observe(output, &mut app, "Extension output history", "H10, H24", 1).contains("fixture.h")
    );

    // F8 opens a module for the format of a file without a header. The module
    // reports that this one is damaged.
    std::fs::write(
        directory.path().join("zip-entries.hxe"),
        include_bytes!("../../../../examples/plugins/zip-entries/zip-entries.hxe"),
    )
    .unwrap();
    let mut app = ui(b"PK\x05\x06");
    control(&mut app, KeyCode::Char('n'));
    key(&mut app, KeyCode::F(2));
    app.paste(directory.path().join("zip-entries.hxe").to_str().unwrap());
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(8));
    assert!(app.run_pending_extension());
    assert!(observe(output, &mut app, "Extension format view", "H24", 1).contains("8Header"));

    // A module can ask for values before it runs.
    std::fs::write(
        directory.path().join("dwords-in-range.hxe"),
        include_bytes!("../../../../examples/plugins/dwords-in-range/dwords-in-range.hxe"),
    )
    .unwrap();
    let mut app = ui(b"\x10\x00\x40\x00ABCD");
    control(&mut app, KeyCode::Char('n'));
    key(&mut app, KeyCode::F(2));
    app.paste(
        directory
            .path()
            .join("dwords-in-range.hxe")
            .to_str()
            .unwrap(),
    );
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert!(observe(output, &mut app, "Extension values", "H10, H24", 1).contains("needs values"));
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension());
    key(&mut app, KeyCode::F(3));
    key(&mut app, KeyCode::F(4));
    key(&mut app, KeyCode::Esc);

    // Rerun past the only matching dword. Each prior result can be removed once.
    app.dispatch(Command::Goto(FileOffset::new(4)));
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert!(app.run_pending_extension());
    assert!(observe(output, &mut app, "Empty extension rerun", "H24", 1).contains("3Clear"));
    key(&mut app, KeyCode::F(3));
    assert!(
        observe(output, &mut app, "Empty rerun with kept entries", "H24", 1).contains("4Remove")
    );
    key(&mut app, KeyCode::F(4));
    observe(output, &mut app, "Extension summary only", "H24", 1);
}

fn save_decisions(output: &mut String) {
    let mut app = ui(b"ABCD");
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "58");
    app.dispatch(Command::SaveCopy);
    app.save_copy_history.remember("fixture-copy.bin".into());
    key(&mut app, KeyCode::PageDown);
    assert!(
        observe(output, &mut app, "Save Copy As path history", "H05, H10", 1)
            .contains("fixture-copy.bin")
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    let revision = app.editor.document().revision().unwrap();
    app.save_display = Some(SaveDisplay::MetadataChoice {
        risk: hiewbie::file::UnverifiedMetadata::WindowsAudit,
        revision: revision.clone(),
    });
    assert!(
        observe(
            output,
            &mut app,
            "Metadata replacement confirmation",
            "H05",
            1
        )
        .contains("(Y)es, (N)o or Alt+S copy ?")
    );
    key(&mut app, KeyCode::Esc);
    app.save_display = Some(SaveDisplay::DenseChoice {
        bytes: 4_294_967_315,
        revision: revision.clone(),
        destination: SaveDestination::Original,
    });
    assert!(
        observe(output, &mut app, "Dense save confirmation", "H05", 1)
            .contains("Save a dense copy")
    );
    key(&mut app, KeyCode::Esc);
    app.save_display = Some(SaveDisplay::Unfinished(Box::new(
        super::unfinished::Review::draft(None, Vec::new()),
    )));
    assert!(
        observe(output, &mut app, "Earlier edit question", "H05", 1)
            .contains("the earlier edit is erased")
    );
    app.save_display = None;
    let review = replace_spill_tests::salvage::review_fixture();
    app.save_display = Some(SaveDisplay::damage(
        SaveDestination::Original,
        review.clone(),
    ));
    assert!(observe(output, &mut app, "Damaged edit ranges", "H05", 1).contains("Ranges 1-4 of 6"));
    key(&mut app, KeyCode::Right);
    assert!(
        observe(output, &mut app, "Intact edit replacement", "H05", 1).contains("(Y)es or (N)o ?")
    );
    key(&mut app, KeyCode::Esc);
    app.save_display = Some(SaveDisplay::damage(
        SaveDestination::Copy("fixture-copy.bin".into()),
        review,
    ));
    screen(&mut app, 80, 25);
    key(&mut app, KeyCode::Right);
    assert!(
        observe(output, &mut app, "Intact edit copy", "H05", 1)
            .contains("Save all other edits to a copy")
    );
    key(&mut app, KeyCode::Esc);
    app.save_display = Some(SaveDisplay::DeviceChoice {
        target: "generated device target".into(),
        revision,
        advisory: false,
    });
    assert!(
        observe(output, &mut app, "Device write confirmation", "H05", 1)
            .contains("Write sectors in place")
    );
    key(&mut app, KeyCode::Esc);
    app.save_display = Some(generated_device_recovery());
    assert!(
        observe(output, &mut app, "Device write recovery", "H05", 1)
            .contains("Generated partial write")
    );
    for (display, context, message) in [
        (
            SaveDisplay::Checkpoint {
                copied: 2,
                total: 4,
            },
            "Save recovery checkpoint",
            "Recording recovery checkpoint",
        ),
        (
            SaveDisplay::Staging {
                copied: 2,
                total: 4,
            },
            "Save staging",
            "Staging the save",
        ),
        (
            SaveDisplay::SyncingCheckpoint,
            "Save checkpoint sync",
            "Syncing recovery checkpoint",
        ),
        (
            SaveDisplay::Finishing(FileWrite::Replace),
            "Save replacement preparation",
            "Finishing file replacement",
        ),
    ] {
        app.save_display = Some(display);
        let frame = observe(output, &mut app, context, "H05", 1);
        assert!(frame.contains(message), "{frame}");
        assert!(!frame.lines().last().unwrap().contains("Update"));
    }
}

fn search_results(output: &mut String) {
    let source = vec![b'A'; 16 * SEARCH_STEP_BYTES];
    let mut app = ui(&source);
    app.editor
        .start_search(SearchRequest::bytes(vec![b'Z']).unwrap());
    app.advance_search();
    assert!(app.editor.is_searching());
    let progress = observe(output, &mut app, "Byte search in progress", "H06–H08", 0);
    assert!(progress.contains("Processing..."), "{progress}");
    key(&mut app, KeyCode::Esc);
    let canceled = observe(
        output,
        &mut app,
        "Canceled byte search notice",
        "H06–H08",
        0,
    );
    assert!(canceled.contains("Aborted"), "{canceled}");
    key(&mut app, KeyCode::Enter);

    app.editor
        .start_search(SearchRequest::bytes(vec![b'Z']).unwrap());
    for _ in 0..32 {
        if !app.editor.is_searching() {
            break;
        }
        app.advance_search();
    }
    assert!(matches!(app.dialog, Some(Dialog::SearchMiss(_))));
    assert!(
        observe(output, &mut app, "Byte search with no match", "H06–H08", 0)
            .contains("Target not found")
    );
    assert_eq!(app.editor.cursor().get(), 0);
}

fn names(output: &mut String) {
    let mut app = ui(b"ABCD");
    key(&mut app, KeyCode::F(12));
    assert!(observe(output, &mut app, "Names with no entries", "H22", 1).contains("╔═+;═"));
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::OpenAnnotations(AnnotationDialog::Text(
        TextAnnotation::Name,
    )));
    assert!(observe(output, &mut app, "New name", "H22", 1).contains("Name at offset"));
    key(&mut app, KeyCode::Esc);
    app.dispatch(Command::SetAnnotationText {
        kind: TextAnnotation::Name,
        domain: AnnotationDomain::File,
        text: AnnotationText::new("entry").unwrap(),
        id: None,
    });
    key(&mut app, KeyCode::F(12));
    assert!(observe(output, &mut app, "Names with a selected name", "H22", 1).contains("entry"));
    app.update_held_modifiers(KeyModifiers::SHIFT, true);
    assert!(observe(output, &mut app, "Names with Shift held", "H22", 1).contains("12Export"));
    app.update_held_modifiers(KeyModifiers::NONE, false);
    app.update_held_modifiers(KeyModifiers::CONTROL, true);
    assert!(observe(output, &mut app, "Names with Ctrl held", "H22", 1).contains("3Bkmark"));
    app.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut app, KeyCode::F(9));
    assert!(observe(output, &mut app, "Names filter", "H22", 1).contains("Enter filter"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(6));
    assert!(observe(output, &mut app, "Names shift", "H22", 1).contains("Shift globals"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(12));
    assert!(observe(output, &mut app, "Names import path", "H10, H22", 1).contains("9Files"));
    key(&mut app, KeyCode::Esc);

    let data = app.editor.export_names(NameFormat::Namet).unwrap();
    let preview = app
        .editor
        .preview_name_transfer(parse(&data, NameFormat::Namet).unwrap())
        .unwrap();
    app.dialog = Some(Dialog::NameTransfer(Box::new(
        super::name_transfer::Panel::review(preview),
    )));
    let review = observe(output, &mut app, "Linker map import review", "H22", 1);
    assert!(
        review.contains("1 records") && review.contains("Replac"),
        "{review}"
    );
    key(&mut app, KeyCode::Esc);
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    assert!(observe(output, &mut app, "Names export path", "H10, H22", 1).contains(".namet░"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(8));
    assert!(observe(output, &mut app, "Names clear question", "H22", 1).contains("Save to file"));
    key(&mut app, KeyCode::Char('n'));
    assert!(app.editor.annotations().entries().is_empty());
    app.dialog = Some(Dialog::Annotations(super::annotations::Panel::Sibling {
        path: "fixture.names".into(),
    }));
    let sibling = observe(output, &mut app, "Names file beside the document", "H22", 1);
    assert!(
        sibling.contains("Import names from fixture.names"),
        "{sibling}"
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.dialog.is_none());
}

fn macros(output: &mut String) {
    let mut app = ui(b"ABCD");
    control(&mut app, KeyCode::Char('-'));
    let empty = observe(output, &mut app, "Macro list with empty slots", "H24", 1);
    assert!(empty.contains("Delay(ms)") && empty.contains("10Load"));
    macro_help_rows(output, &mut app, "Macro list Help with empty slots");
    key(&mut app, KeyCode::F(10));
    assert!(
        observe(output, &mut app, "Macro load path", "H10, H24", 0)
            .contains("Load macro from file")
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(4));
    assert!(observe(output, &mut app, "Macro delay", "H24", 0).contains("milliseconds"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    app.toggle_recording();
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    app.toggle_recording();
    control(&mut app, KeyCode::Char('-'));
    assert!(
        observe(output, &mut app, "Macro list with a recording", "H24", 1).contains("*0 .S    2")
    );
    macro_help_rows(output, &mut app, "Macro list Help with a recording");
    key(&mut app, KeyCode::Char('i'));
    assert!(observe(output, &mut app, "Macro step list", "H24", 0).contains("'X' = Delete step"));
    macro_help_rows(output, &mut app, "Macro step Help at the first step");
    key(&mut app, KeyCode::Char('x'));
    macro_help_rows(output, &mut app, "Macro step Help with one step left");
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(5));
    assert!(observe(output, &mut app, "Macro rename", "H10, H24", 0).contains("Macro name"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(9));
    assert!(
        observe(output, &mut app, "Macro store path", "H10, H24", 0)
            .contains("Store macro to file")
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::F(8));
    assert!(observe(output, &mut app, "Macro unload question", "H24", 0).contains("(Y)es or (N)o"));
}

fn macro_help_rows(output: &mut String, app: &mut Ui<MemorySource>, context: &str) {
    control(app, KeyCode::Char('g'));
    resize::editor(context, app);
    let rows = app
        .active_help()
        .unwrap()
        .binding_rows()
        .map(|(_, binding)| {
            // macOS shows F11 as C-n; the inventory names the key itself so
            // that every host produces the same table.
            let key = match (binding.key.code, binding.key.modifiers) {
                (KeyCode::F(slot), KeyModifiers::NONE) => format!("F{slot}"),
                _ => binding.key_label(),
            };
            let mut row = format!("`{key}` {}", binding.label);
            if !binding.available {
                write!(row, " **Unavailable** ({})", binding.description).unwrap();
            }
            row
        })
        .collect::<Vec<_>>();
    assert!(!rows.is_empty(), "{context}");
    writeln!(output, "| {context} | H24 | {} |", rows.join("<br>")).unwrap();
    key(app, KeyCode::Esc);
}

fn exports(output: &mut String) {
    let mut app = ui(b"ABCD");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let frame = terminal.draw(|frame| app.render(frame)).unwrap();
    app.screen_export = Some(ScreenPrompt::new(
        screen_export::snapshot(frame.buffer, crate::settings::PositionBar::Left).unwrap(),
    ));
    let draft = observe(output, &mut app, "Screen export in HIEW format", "H24", 1);
    assert!(draft.contains("Save screen (HIEW)"));
    key(&mut app, KeyCode::F(2));
    assert!(
        observe(output, &mut app, "Screen export in UTF-8", "H24", 1)
            .contains("Save full screen (UTF-8)")
    );
    app.screen_history.remember("screen.txt".into());
    key(&mut app, KeyCode::PageDown);
    assert!(
        observe(
            output,
            &mut app,
            "Screen export path history",
            "H10, H24",
            1
        )
        .contains("History")
    );
    key(&mut app, KeyCode::Enter);

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let path = directory.path().join("screen.txt");
    std::fs::write(&source, b"ABCD").unwrap();
    std::fs::write(&path, b"previous screen").unwrap();
    let destination =
        ScreenDestination::prepare(&FileSource::open(source).unwrap(), &path).unwrap();
    assert!(destination.requires_confirmation());
    app.screen_export
        .as_mut()
        .unwrap()
        .confirm_destination(destination);
    assert!(
        observe(
            output,
            &mut app,
            "Screen export replace confirmation",
            "H24",
            1
        )
        .contains("Replace the existing file")
    );
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    assert_eq!(std::fs::read(path).unwrap(), b"previous screen");

    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "90");
    app.open_patches();
    assert!(observe(output, &mut app, "Pending patch review", "H03, H13", 1).contains("2Export"));
    app.update_held_modifiers(KeyModifiers::SHIFT, true);
    assert!(
        observe(
            output,
            &mut app,
            "Pending patch review with Shift held",
            "H03, H13",
            1
        )
        .contains("2Export")
    );
    app.update_held_modifiers(KeyModifiers::NONE, false);
    key(&mut app, KeyCode::F(2));
    assert!(observe(output, &mut app, "Patch export path", "H10, H13", 1).contains("Export patch"));
    app.confirm_patch_output();
    assert!(
        observe(
            output,
            &mut app,
            "Patch export replace confirmation",
            "H13",
            1
        )
        .contains("Replace the existing file")
    );
}

fn references(output: &mut String) {
    let data = b"\xEB\x06abcdef\xC3";
    let mut app = ui(data);
    app.dispatch(Command::Goto(FileOffset::new(8)));
    app.dispatch(Command::OpenReferenceList {
        scope: Some(ReferenceScope::Image),
        raw_pointers: None,
    });
    assert!(
        observe(output, &mut app, "Reference list while scanning", "H18", 1).contains("Scanning")
    );
    assert!(app.scanning_reference_list());
    control(&mut app, KeyCode::Char('g'));
    assert!(!app.scanning_reference_list());
    assert!(
        observe(
            output,
            &mut app,
            "Reference list Help while scan is paused",
            "H18",
            0
        )
        .contains("[Reference results]")
    );
    key(&mut app, KeyCode::Esc);
    assert!(app.scanning_reference_list());
    for _ in 0..data.len() {
        if app.editor.step_reference_list(4096).unwrap()
            == hiewbie_core::ReferenceListProgress::Complete
        {
            break;
        }
    }
    let results = observe(output, &mut app, "Reference list with a match", "H18", 1);
    assert!(
        results.contains("1 hits") && results.contains("EB06"),
        "{results}"
    );
}
