//! F11 rows for original HEM modules. The run tests need the 32-bit helper
//! and the fixture module that Windows CI builds and names in
//! `HIEWBIE_HEM_HOST` and `HIEWBIE_HEM_FIXTURE`; without them they return
//! early.

use super::*;
use crate::terminal::extensions::ExtensionPicker;
use crate::terminal::hem::HemDialog;
use hiewbie_core::formats::FileRange;
use hiewbie_hem::wire;
use sha2::Digest;

#[cfg(target_os = "macos")]
#[path = "hem_catalog_tests.rs"]
mod catalog;

/// The smallest PE32 x86 DLL header that the module check accepts, with
/// `tail` after it so that files differ.
fn dll(tail: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
    bytes[0x44..0x46].copy_from_slice(&0x014Cu16.to_le_bytes());
    bytes[0x54..0x56].copy_from_slice(&0xE0u16.to_le_bytes());
    bytes[0x56..0x58].copy_from_slice(&0x2102u16.to_le_bytes());
    bytes[0x58..0x5A].copy_from_slice(&0x010Bu16.to_le_bytes());
    // ImageBase, which F6 Info reads as the preferred base.
    bytes[0x74..0x78].copy_from_slice(&0x1000_0000u32.to_le_bytes());
    bytes.extend_from_slice(tail);
    bytes
}

/// The SHA-256 of `bytes` as the grants and the registration cache name it.
fn sha256(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A Ui whose module folder holds `modules` and whose grants live in the
/// same temporary directory.
fn with_modules(bytes: &[u8], modules: &[(&str, &[u8])]) -> (tempfile::TempDir, Ui<MemorySource>) {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("Hem");
    std::fs::create_dir(&folder).unwrap();
    for (name, content) in modules {
        std::fs::write(folder.join(name), content).unwrap();
    }
    std::fs::write(folder.join("notes.txt"), b"not a module").unwrap();
    let mut ui = ui(bytes);
    ui.hem.directory = Some(folder);
    ui.hem.grants_path = Some(directory.path().join("hem-grants.json"));
    (directory, ui)
}

fn picker<S: ByteSource>(ui: &mut Ui<S>) -> &mut ExtensionPicker {
    match &mut ui.dialog {
        Some(Dialog::Extensions(picker)) => picker,
        _ => panic!("the extension catalog is not open"),
    }
}

fn hem_dialog<S: ByteSource>(ui: &mut Ui<S>) -> Option<&mut HemDialog> {
    picker(ui).hem.as_deref_mut()
}

/// Opens F11 and selects the first module row. Modules that cannot run
/// here show only with F5 Hidden, as HIEW lists modules that are not loaded.
fn select_first_module<S: ByteSource>(ui: &mut Ui<S>) {
    if ui.dialog.is_none() {
        key(ui, KeyCode::F(11));
    }
    if ui.first_module_row().is_none() {
        key(ui, KeyCode::F(5));
    }
    let first = ui.first_module_row().expect("a module row");
    while picker(ui).selected_row() < first {
        key(ui, KeyCode::Down);
    }
    while picker(ui).selected_row() > first {
        key(ui, KeyCode::Up);
    }
}

#[test]
fn module_rows_follow_the_catalog_and_say_why_they_cannot_run() {
    let (_directory, mut ui) = with_modules(b"data", &[("b.hem", b"two"), ("A.HEM", b"one")]);
    select_first_module(&mut ui);
    assert_eq!(ui.hem.len(), 2);
    let names: Vec<_> = ui.hem.files.iter().map(|file| file.file.as_str()).collect();
    assert_eq!(names, ["A.HEM", "b.hem"]);
    let text = screen(&mut ui, 100, 30);
    #[cfg(windows)]
    let availability = "Native";
    #[cfg(not(windows))]
    let availability = "Unavailable";
    assert!(
        text.contains(&format!("A.HEM (HEM · {availability})")),
        "{text}"
    );
    assert!(
        text.contains(&format!("b.hem (HEM · {availability})")),
        "{text}"
    );
    if crate::hem_run::helper_path().is_ok() {
        return;
    }
    assert!(text.contains(crate::hem_run::HELPER_NAME), "{text}");
    key(&mut ui, KeyCode::Enter);
    assert!(hem_dialog(&mut ui).is_none());
    assert!(
        picker(&mut ui)
            .error
            .as_deref()
            .is_some_and(|error| error.contains(crate::hem_run::HELPER_NAME)),
    );
}

/// The title and body rows of the F6 Info box, at most 66 cells wide and
/// centered, with its frame two columns inside.
fn info_box<S: ByteSource>(ui: &mut Ui<S>, width: u16, height: u16) -> (String, Vec<String>) {
    let text = screen(ui, width, height);
    let rows: Vec<Vec<char>> = text.lines().map(|row| row.chars().collect()).collect();
    let frame = usize::from(width.saturating_sub(66) / 2 + 2);
    let right = frame + usize::from(width.min(66)) - 5;
    // In a narrow window the underlying catalog can have the same width.
    let top = rows
        .iter()
        .rposition(|row| row.get(frame) == Some(&'╔'))
        .unwrap_or_else(|| panic!("no Info box\n{text}"));
    let bottom = (top..rows.len())
        .find(|&y| rows[y].get(frame) == Some(&'╚'))
        .unwrap_or_else(|| panic!("no Info frame\n{text}"));
    let inner = |y: usize, from: usize, to: usize| rows[y][from..to].iter().collect::<String>();
    let title = inner(top, frame + 1, right).trim_matches('═').to_owned();
    let body = (top + 1..bottom)
        .map(|y| {
            assert_eq!(rows[y][right], '║', "frame at row {y}\n{text}");
            inner(y, frame + 2, right).trim_end().to_owned()
        })
        .collect();
    (title, body)
}

/// The footer of the catalog says what is missing, and F6 says why.
#[test]
fn a_missing_helper_has_a_short_footer_and_its_reason_in_info() {
    let reason = format!(
        "{} is missing next to the editor; reinstall the package",
        crate::hem_run::HELPER_NAME
    );
    let modules: [&[(&str, &[u8])]; 2] = [&[], &[("A.HEM", b"one")]];
    for (modules, installed) in modules
        .into_iter()
        .zip(["No HEM modules in", "of 1 HEM modules"])
    {
        let (_directory, mut ui) = with_modules(b"data", modules);
        key(&mut ui, KeyCode::F(11));
        for (width, height) in [(80, 25), (100, 35)] {
            ui.hem.unavailable = Some(reason.clone());
            let text = screen(&mut ui, width, height);
            assert!(text.contains("║ HEM helper is not installed "), "{text}");
            key(&mut ui, KeyCode::F(6));
            let (title, body) = info_box(&mut ui, width, height);
            assert_eq!(title, "First block byte");
            let helper = body
                .iter()
                .position(|row| row.starts_with("HEM helper:  "))
                .unwrap_or_else(|| panic!("no helper row in {body:?}"));
            let said: Vec<&str> = body[helper..].iter().map(|row| row[13..].trim()).collect();
            assert_eq!(
                said.join(" "),
                format!("{reason}. The .hxe extensions work without it.")
            );
            key(&mut ui, KeyCode::Esc);

            // With the helper the footer counts modules, and Info has no row.
            ui.hem.unavailable = None;
            let text = screen(&mut ui, width, height);
            assert!(!text.contains("HEM helper"), "{text}");
            if cfg!(not(windows)) || modules.is_empty() {
                assert!(text.contains(installed), "{text}");
            }
            key(&mut ui, KeyCode::F(6));
            let (_, body) = info_box(&mut ui, width, height);
            assert!(
                !body.iter().any(|row| row.contains("HEM helper")),
                "{body:?}"
            );
            key(&mut ui, KeyCode::Esc);
        }
    }
}

/// A registration as a helper reports it.
fn registration(flags: u32, short_name: &str, load_address: Option<u32>) -> wire::Module {
    wire::Module {
        flags,
        sdk: (0, 53),
        version: (2, 0),
        short_name: short_name.into(),
        name: format!("{short_name} module"),
        about: ["One".into(), "Two".into(), "Three".into()],
        unload: true,
        hem2hem: true,
        load_address,
        dep: wire::Dep::Unknown,
    }
}

#[test]
fn f11_02_keeps_the_hem_outcome_in_the_existing_status_row() {
    let title = "Load debug symbols as HEIW local names";
    let reason = "the module does not support this kind of file";
    for (file, message, expected) in [
        (
            "PESniffer.hem",
            format!("PESniffer.hem: {reason}"),
            format!("PESniffer.hem: {reason}"),
        ),
        (
            "PESniffer.hem",
            format!("PESniffer.hem: {reason}; the document is unchanged"),
            "PESniffer.hem does not support this kind of file. No changes.".into(),
        ),
        (
            "DSymLoad.hem",
            format!("{title}: the document is unchanged"),
            "DSymLoad.hem: the document is unchanged".into(),
        ),
    ] {
        let (_directory, mut ui) = with_modules(b"data", &[(file, &dll(b"a"))]);
        select_first_module(&mut ui);
        let path = ui.hem.files[0].path.clone();
        let mut module = registration(0, "test", None);
        module.name = title.into();
        ui.hem.record_registration(&path, module, None, false);
        for (columns, rows) in [(80, 25), (100, 35)] {
            picker(&mut ui).error = None;
            let before = screen_cells(&mut ui, columns, rows);
            picker(&mut ui).error = Some(message.clone());
            let after = screen_cells(&mut ui, columns, rows);
            let x = (columns - 62) / 2;
            let y = rows - 6;
            let status: String = (x..x + 62).map(|i| after[(i, y)].symbol()).collect();
            assert_eq!(status.trim_end(), expected);
            for row in 0..rows {
                for col in 0..columns {
                    if row != y || !(x..x + 62).contains(&col) {
                        assert_eq!(before[(col, row)], after[(col, row)], "at {col},{row}");
                    }
                }
            }
        }
        assert_unchanged(&mut ui, b"data");
    }
}

/// The DEP row before a load reports it: the native helper has not said,
/// and the portable runtime has no DEP (F11-10).
fn dep_before_load() -> &'static str {
    if cfg!(windows) {
        "DEP:         Unknown"
    } else {
        "DEP:         N/A (emulated x86 execution)"
    }
}

/// The load address label before a load reports its runtime: the portable
/// runtime names the address as the emulator's (F11-08).
fn address_before_load() -> &'static str {
    if cfg!(windows) {
        "Last load address:"
    } else {
        "Emulator load address:"
    }
}

/// F6 on a module that has not registered in this session loads it for its
/// registration (F11-07), after the same grant as a run, through the same
/// helper. Declining or canceling the load still shows Info, with what is
/// known without loading: the preferred base from the PE header (F11-08) and
/// N/A where only a load or a run can tell. A failed load names its error.
#[test]
fn info_loads_a_module_for_its_registration_after_the_same_grant_as_a_run() {
    let module = dll(b"info");
    let (directory, mut ui) = with_modules(b"data", &[("one.hem", &module)]);
    ui.hem.scan(false);
    // The flow up to the helper does not depend on the host.
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::F(6));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent {
            purpose: crate::terminal::hem::Purpose::Info,
            ..
        })
    ));
    let consent = screen(&mut ui, 100, 30);
    assert!(
        consent.contains("Load HEM module one.hem to retrieve metadata?"),
        "{consent}"
    );
    assert!(
        consent.contains("Info runs its load and registration code, not its entry point."),
        "{consent}"
    );
    assert!(
        consent.contains("5Once") && consent.contains("8Deny"),
        "{consent}"
    );
    // The same DEP semantics as Info: the native helper follows the mark,
    // and emulation is not DEP.
    assert!(
        consent.contains(if cfg!(windows) {
            "DEP for this load: Disabled (legacy compatibility)"
        } else {
            "DEP: N/A (emulated x86 execution); no DEP-equivalent protection."
        }),
        "{consent}"
    );
    assert!(!consent.contains("predates"), "{consent}");
    key(&mut ui, KeyCode::Esc);
    assert!(hem_dialog(&mut ui).is_none());
    let (title, body) = info_box(&mut ui, 100, 35);
    assert_eq!(title, "one.hem");
    for row in [
        "Preferred base: 10000000",
        &format!("{} N/A", address_before_load()),
        "Memory stat: N/A",
        "SDK memory:  N/A",
        dep_before_load(),
        "Discovery:   offered",
        "Metadata:    not retrieved: loading was declined",
        "Resident:    no",
        "Last result: Not run in this session",
    ] {
        assert!(body.iter().any(|line| line == row), "{row}\n{body:#?}");
    }
    assert_nothing_says_loaded(&body);
    assert!(
        !body.iter().any(|row| row.starts_with("Hem Version:")),
        "{body:#?}"
    );
    assert!(!directory.path().join("hem-grants.json").exists());
    key(&mut ui, KeyCode::Esc);

    // Alt+F5 grants the file as for a run; the load ends in Info.
    key(&mut ui, KeyCode::F(6));
    alt(&mut ui, KeyCode::F(5));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Starting {
            purpose: crate::terminal::hem::Purpose::Info,
            ..
        })
    ));
    let saved = std::fs::read_to_string(directory.path().join("hem-grants.json")).unwrap();
    assert!(saved.contains("one.hem"), "{saved}");
    run_until_settled(&mut ui);
    assert!(hem_dialog(&mut ui).is_none());
    let (_, body) = info_box(&mut ui, 100, 35);
    if std::env::var_os("HIEWBIE_HEM_HOST").is_some() {
        // The helper refuses the header-only module. The error is the last
        // labeled row and may continue on the rows under it.
        let at = body
            .iter()
            .position(|row| row.starts_with("Load error:  "))
            .unwrap_or_else(|| panic!("{body:#?}"));
        assert!(
            !body[at..].join(" ").contains("data execution prevention"),
            "DEP has its own row: {body:#?}"
        );
        assert!(
            body.iter()
                .any(|row| row == "Metadata:    not retrieved: the load failed"),
            "{body:#?}"
        );
        // The helper said what DEP was when the load failed.
        let dep = body.iter().find(|row| row.starts_with("DEP:")).unwrap();
        assert_ne!(dep, "DEP:         Unknown", "{body:#?}");
    } else {
        // Without a helper nothing loaded, and nothing failed to load.
        assert!(
            body.iter().any(|row| row.starts_with("Not loaded: ")),
            "{body:#?}"
        );
        assert!(
            body.iter()
                .any(|row| row == "Metadata:    not retrieved: the helper did not start"),
            "{body:#?}"
        );
        assert!(
            !body.iter().any(|row| row.starts_with("Load error:")),
            "{body:#?}"
        );
        assert!(body.iter().any(|row| row == dep_before_load()), "{body:#?}");
    }
    assert!(body.iter().any(|row| row == "Resident:    no"), "{body:#?}");
    assert_eq!(bytes(&mut ui), b"data");
    key(&mut ui, KeyCode::Esc);

    // A granted file loads without asking; Esc cancels the load into Info.
    key(&mut ui, KeyCode::F(6));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Starting { .. })
    ));
    key(&mut ui, KeyCode::Esc);
    assert!(hem_dialog(&mut ui).is_none());
    let (_, body) = info_box(&mut ui, 100, 35);
    assert!(
        body.iter()
            .any(|row| row == "Metadata:    not retrieved: loading was canceled"),
        "{body:#?}"
    );
    assert_nothing_says_loaded(&body);
}

/// No Info row calls a module loaded: its helper ended, or it never loaded.
/// Discovery, metadata, residency and the result have rows of their own.
fn assert_nothing_says_loaded(body: &[String]) {
    assert!(
        !body.iter().any(|row| row.starts_with("State:")
            || row.split([' ', ',', ';']).any(|word| word == "loaded")),
        "{body:#?}"
    );
}

/// Info shows a registration from this session at once, without a load,
/// while the file is the one that registered: HIEW 8.63's rows, words and
/// order, then the load address and the SDK memory counters (F11-08 and
/// F11-09). A changed file loads again.
#[test]
fn info_shows_a_cached_registration_in_hiews_rows_and_the_diagnostics() {
    let first_module = dll(b"a");
    let (_directory, mut ui) = with_modules(b"data", &[("a.hem", &first_module)]);
    select_first_module(&mut ui);
    let first = ui.hem.files[0].path.clone();
    ui.hem.record_registration(
        &first,
        wire::Module {
            flags: 0x8000_1206,
            sdk: (0, 46),
            version: (1, 5),
            short_name: "A short".into(),
            name: "A module".into(),
            about: [String::new(), "About a".into(), String::new()],
            unload: false,
            hem2hem: false,
            load_address: Some(0x0280_0000),
            dep: wire::Dep::DisabledForCompatibility,
        },
        Some(sha256(&first_module)),
        false,
    );
    ui.hem.facts_mut(&first).dep = Some(wire::Dep::DisabledForCompatibility);
    for (width, height) in [(80_u16, 25_u16), (100, 35)] {
        key(&mut ui, KeyCode::F(6));
        assert!(hem_dialog(&mut ui).is_none(), "a cached registration");
        let (title, body) = info_box(&mut ui, width, height);
        assert_eq!(title, "A short");
        let at = body
            .iter()
            .position(|row| row.starts_with("Hem Version:"))
            .unwrap_or_else(|| panic!("{body:#?}"));
        assert_eq!(
            body[at - 3..at + 9],
            [
                "",
                "About a",
                "",
                "Hem Version: 1.05   SDK Version: 0.46",
                "Mode(s):     Hex  Code  (Block Only)",
                "Type(s):     PE PE+",
                "Hem2HemGate: none",
                "Preferred base: 10000000",
                "Last load address: 02800000 (historical)",
                "Memory stat: N/A",
                "SDK memory:  N/A",
                "DEP:         Disabled (legacy compatibility)",
            ]
        );
        assert!(body[at + 9].starts_with("a.hem · HEM · "), "{body:#?}");
        // At 80×25 these rows are below the fold.
        if height == 35 {
            // Discovery depends on whether this host has a helper.
            let at = body
                .iter()
                .position(|row| row.starts_with("Discovery:   "))
                .unwrap_or_else(|| panic!("{body:#?}"));
            assert_eq!(
                body[at + 1..at + 3],
                [
                    "Metadata:    registered; cached until the file changes",
                    "Resident:    no",
                ]
            );
        }
        assert_nothing_says_loaded(&body);
        key(&mut ui, KeyCode::Esc);
    }

    ui.hem.record_memory(
        &first,
        Some(wire::MemoryStats {
            allocations: 3,
            frees: 2,
            reallocations: 1,
            live_blocks: 1,
            live_bytes: 64,
            peak_bytes: 4160,
        }),
    );
    key(&mut ui, KeyCode::F(6));
    let (_, body) = info_box(&mut ui, 100, 35);
    let at = body
        .iter()
        .position(|row| row.starts_with("Memory stat:"))
        .unwrap();
    assert_eq!(
        body[at..at + 4],
        [
            "Memory stat: balance +1, reallocs 1",
            "SDK memory:  allocs 3, frees 2, live blocks 1 (64 bytes),",
            "             peak 4160 bytes; HEM SDK calls only, not",
            "             process memory",
        ]
    );
    key(&mut ui, KeyCode::Esc);

    // A changed file is another module: Info loads it again.
    std::fs::write(&first, dll(b"changed")).unwrap();
    ui.hem.unavailable = None;
    key(&mut ui, KeyCode::F(6));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
}

/// Three About lines at the ABI limit and a wide path stay complete at every
/// width, and Esc returns to the same module row.
#[test]
fn info_keeps_three_full_about_rows_and_a_wide_path_across_resize_and_return() {
    use hiewbie_hem::abi::ABOUT_SIZE;

    let image = dll(b"long about");
    let file = format!("{}-last.hem", "界".repeat(34));
    let (_directory, mut ui) = with_modules(b"data", &[(&file, &image)]);
    select_first_module(&mut ui);
    let at = picker(&mut ui).selected_row();
    let path = ui.hem.files[0].path.clone();
    let mut module = registration(0, "Example", None);
    let about = ["A", "B", "C"].map(|letter| letter.repeat(ABOUT_SIZE));
    module.about.clone_from(&about);
    ui.hem
        .record_registration(&path, module, Some(sha256(&image)), false);

    key(&mut ui, KeyCode::F(6));
    for width in [80, 32, 335] {
        let (title, body) = info_box(&mut ui, width, 55);
        assert_eq!(title, "Example");
        let first = body
            .iter()
            .position(|line| line.starts_with("AAAA"))
            .unwrap();
        let count = if width == 32 { 6 } else { 3 };
        assert_eq!(body[first..first + count].concat(), about.concat());
        assert!(body[first + count].starts_with("Hem Version:"));
        // TestBackend represents the second cell of a wide glyph as a blank.
        let shown = body[..first].concat().replace(' ', "");
        assert!(
            shown.ends_with(&file),
            "lost part of the filename at {width} columns"
        );
    }
    let (_, short) = info_box(&mut ui, 32, 10);
    assert!(short.iter().any(|line| line.starts_with("Rows 1-")));
    key(&mut ui, KeyCode::End);
    let (_, end) = info_box(&mut ui, 32, 10);
    assert_ne!(end, short);
    key(&mut ui, KeyCode::Home);
    assert_eq!(info_box(&mut ui, 32, 10).1, short);
    key(&mut ui, KeyCode::Esc);
    assert_eq!(picker(&mut ui).selected_row(), at);
    let list = screen(&mut ui, 80, 25);
    assert!(!list.contains("AAAA"));
    key(&mut ui, KeyCode::F(6));
    assert_eq!(info_box(&mut ui, 80, 25).0, "Example");
    assert!(!ui.editor.document().is_dirty());
}

/// Type(s) names every kind the SDK defines, the TE kinds included, and
/// each other set bit as its value (F11-11). A row too long for the box
/// continues under its value; a box taller than the screen scrolls, and
/// the position row says so. HIEW writes the row through the frame.
#[test]
fn info_wraps_type_rows_inside_the_frame_and_scrolls_a_tall_box() {
    let peer = dll(b"b");
    let (_directory, mut ui) = with_modules(b"data", &[("b.hem", &peer)]);
    select_first_module(&mut ui);
    let path = ui.hem.files[0].path.clone();
    ui.hem.record_registration(
        &path,
        registration(0x0003_FFDF, "Hashes", Some(0x7535_0000)),
        Some(sha256(&peer)),
        false,
    );
    key(&mut ui, KeyCode::F(6));
    let (title, body) = info_box(&mut ui, 100, 35);
    assert_eq!(title, "Hashes");
    let at = body
        .iter()
        .position(|row| row.starts_with("Type(s):"))
        .unwrap();
    assert_eq!(
        body[at - 2..at + 3],
        [
            "Hem Version: 2.00   SDK Version: 0.53",
            "Mode(s):     Text  Hex  Code",
            "Type(s):     Disk File NE LE LX PE PE+ NLM ELF E64 MCH M64",
            "             TE TE64",
            "Hem2HemGate: Present",
        ]
    );
    assert!(
        !body.iter().any(|row| row.starts_with("Rows ")),
        "{body:#?}"
    );
    key(&mut ui, KeyCode::Esc);

    ui.hem.record_registration(
        &path,
        registration(0xC004_0021, "Odd", None),
        Some(sha256(&peer)),
        true,
    );
    // Enough rows to pass 80×25 whatever the length of the temporary path:
    // the SDK memory row takes three.
    ui.hem.record_memory(
        &path,
        Some(wire::MemoryStats {
            allocations: 1,
            frees: 1,
            reallocations: 0,
            live_blocks: 0,
            live_bytes: 0,
            peak_bytes: 128,
        }),
    );
    key(&mut ui, KeyCode::F(6));
    let (title, body) = info_box(&mut ui, 80, 25);
    assert_eq!(title, "Odd");
    assert!(
        body.iter()
            .any(|row| row == "Mode(s):     Text  (Block Only)"),
        "{body:#?}"
    );
    assert!(
        body.iter()
            .any(|row| row == "Type(s):     0x00000020 0x00040000 0x40000000"),
        "{body:#?}"
    );
    let position = body
        .iter()
        .rev()
        .find(|row| row.starts_with("Rows "))
        .unwrap();
    assert!(
        position.starts_with("Rows 1-") && position.ends_with("; ↑/↓ scroll"),
        "{body:#?}"
    );
    assert!(
        !body.iter().any(|row| row.starts_with("Last result:")),
        "{body:#?}"
    );
    key(&mut ui, KeyCode::End);
    let (_, end) = info_box(&mut ui, 80, 25);
    assert_eq!(end.len(), body.len(), "the box keeps its height");
    assert!(
        end.iter()
            .any(|row| row == "Last result: Not run in this session"),
        "{end:#?}"
    );
    assert_ne!(end[0], body[0], "{end:#?}");
    let position = end
        .iter()
        .rev()
        .find(|row| row.starts_with("Rows "))
        .unwrap();
    assert!(!position.starts_with("Rows 1-"), "{end:#?}");
    key(&mut ui, KeyCode::Up);
    let (_, up) = info_box(&mut ui, 80, 25);
    // One row up: the lines move down by one under the same position row.
    let (up_lines, end_lines) = (&up[..up.len() - 1], &end[..end.len() - 1]);
    assert_eq!(up_lines[1..], end_lines[..end_lines.len() - 1], "{up:#?}");
    key(&mut ui, KeyCode::Home);
    let (_, home) = info_box(&mut ui, 80, 25);
    assert_eq!(home, body);
    key(&mut ui, KeyCode::Esc);
    let list = screen(&mut ui, 80, 25);
    assert!(!list.contains("↑/↓ scroll"), "{list}");
}

/// A module that registered only a Hem2Hem gate is a peer, not a failure
/// (F11-10): Info keeps its registration rows, says that it cannot run on
/// its own and why, and keeps Load error for a load that failed. The data
/// execution prevention note of its load has a row of its own.
#[test]
fn info_shows_a_peer_only_module_with_its_registration_and_no_load_error() {
    let peer = dll(b"two");
    let (_directory, mut ui) = with_modules(b"data", &[("Sample2.hem", &peer)]);
    select_first_module(&mut ui);
    let path = ui.hem.files[0].path.clone();
    let mut module = registration(0, "Sample TWO", Some(0x1000_0000));
    module.about = ["Sample 2".into(), String::new(), String::new()];
    ui.hem
        .record_registration(&path, module, Some(sha256(&peer)), true);
    ui.hem.facts_mut(&path).dep = Some(wire::Dep::DisabledForCompatibility);
    key(&mut ui, KeyCode::F(6));
    let (title, body) = info_box(&mut ui, 100, 35);
    assert_eq!(title, "Sample TWO");
    let at = body
        .iter()
        .position(|row| row.starts_with("Hem2HemGate:"))
        .unwrap();
    assert_eq!(
        body[at - 2..at + 7],
        [
            "Mode(s):",
            "Type(s):",
            "Hem2HemGate: Present",
            "Direct execution: unavailable (Hem2Hem-only module)",
            "Preferred base: 10000000",
            "Last load address: 10000000 (historical)",
            "Memory stat: N/A",
            "SDK memory:  N/A",
            "DEP:         Disabled (legacy compatibility)",
        ]
    );
    assert_eq!(body.last().unwrap(), "Last result: Not run in this session");
    assert!(
        !body.iter().any(|row| row.starts_with("Load error:")),
        "{body:#?}"
    );
}

/// Info keeps discovery, registration metadata, residency and the last
/// result apart, and calls none of them "loaded": a failed load says that the
/// metadata was not retrieved and why, F9 withdraws the module and F10 offers
/// it again, and a registration stays cached after its helper ended.
#[test]
fn info_names_discovery_metadata_residency_and_result_apart() {
    let module = dll(b"states");
    let (_directory, mut ui) = with_modules(b"data", &[("s.hem", &module)]);
    ui.hem.scan(false);
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    let path = ui.hem.files[0].path.clone();
    let rows = |ui: &mut Ui<MemorySource>| {
        let (_, body) = info_box(ui, 100, 35);
        key(ui, KeyCode::Esc);
        assert_nothing_says_loaded(&body);
        let at = body
            .iter()
            .position(|row| row.starts_with("Discovery:"))
            .unwrap_or_else(|| panic!("{body:#?}"));
        body[at..].to_vec()
    };

    // F6 asks before it loads an unregistered module; Esc declines.
    let decline = |ui: &mut Ui<MemorySource>| {
        key(ui, KeyCode::F(6));
        if matches!(hem_dialog(ui), Some(HemDialog::Consent { .. })) {
            key(ui, KeyCode::Esc);
        }
    };

    ui.hem
        .record_load_error(&path, "the module refused to load (-3)".into());
    ui.hem.facts_mut(&path).dep = Some(wire::Dep::Enabled);
    let (_, body) = {
        key(&mut ui, KeyCode::F(6));
        assert!(matches!(
            hem_dialog(&mut ui),
            Some(HemDialog::Consent { .. })
        ));
        key(&mut ui, KeyCode::Esc);
        info_box(&mut ui, 100, 35)
    };
    key(&mut ui, KeyCode::Esc);
    assert_nothing_says_loaded(&body);
    let at = body
        .iter()
        .position(|row| row.starts_with("Discovery:"))
        .unwrap();
    // The decline is newer than the failed load; the error stays.
    assert_eq!(
        body[at..],
        [
            "Discovery:   offered",
            "Metadata:    not retrieved: loading was declined",
            "Resident:    no",
            "Load error:  the module refused to load (-3)",
        ]
    );
    ui.hem
        .record_load_error(&path, "the module refused to load (-3)".into());
    // Info for a failed load without a newer decline.
    ui.show_hem_info(&path, None);
    assert_eq!(
        rows(&mut ui)[1],
        "Metadata:    not retrieved: the load failed"
    );

    key(&mut ui, KeyCode::F(9));
    decline(&mut ui);
    assert_eq!(
        rows(&mut ui)[0],
        "Discovery:   withdrawn with F9; F10 offers it again"
    );
    key(&mut ui, KeyCode::F(10));

    ui.hem.record_registration(
        &path,
        registration(flag_file_hex(), "States", Some(0x2600_0000)),
        Some(sha256(&module)),
        false,
    );
    ui.hem.record_result(&path, "OK".into());
    key(&mut ui, KeyCode::F(6));
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(
        rows(&mut ui),
        [
            "Discovery:   offered",
            "Metadata:    registered; cached until the file changes",
            "Resident:    no",
            "Last result: OK",
        ]
    );
}

fn flag_file_hex() -> u32 {
    hiewbie_hem::abi::flag::FILE | hiewbie_hem::abi::flag::HEX
}

#[cfg(not(windows))]
#[test]
fn unqualified_module_is_offered_as_best_effort_before_any_grant() {
    let module = dll(b"unqualified F11 artifact");
    let (directory, mut ui) = with_modules(b"data", &[("unknown.hem", &module)]);
    ui.hem.scan(false);
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    let catalog = screen(&mut ui, 100, 30);
    assert!(
        catalog.contains("unknown.hem (HEM · Best effort)"),
        "{catalog}"
    );
    assert!(catalog.contains("0 qualified · 1 best effort"), "{catalog}");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
    let consent = screen(&mut ui, 100, 30);
    assert!(consent.contains("Status: Best effort"), "{consent}");
    assert!(consent.contains("same bounded, restricted"), "{consent}");
    key(&mut ui, KeyCode::F(8));
    assert!(hem_dialog(&mut ui).is_none());
    assert!(!directory.path().join("hem-grants.json").exists());
}

/// The consent says what DEP will be for this load, in F6 Info's words: on
/// for a module with the NX-compatible mark (F11-10).
#[cfg(windows)]
#[test]
fn a_module_marked_for_dep_asks_with_dep_enabled() {
    let mut marked = dll(b"marked");
    // DllCharacteristics: IMAGE_DLLCHARACTERISTICS_NX_COMPAT.
    marked[0x9E..0xA0].copy_from_slice(&0x0100u16.to_le_bytes());
    let (_directory, mut ui) = with_modules(b"data", &[("one.hem", &marked)]);
    ui.hem.scan(false);
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Run the HEM module one.hem?"), "{text}");
    assert!(text.contains("DEP for this load: Enabled"), "{text}");
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent {
            without_dep: false,
            ..
        })
    ));
}

#[cfg(not(windows))]
#[test]
fn portable_module_rows_and_consent_show_the_resolved_resource_policy() {
    use hiewbie_hem::portable::{ModuleOverride, ResourcePolicy};

    let module = dll(b"resource policy");
    let digest: [u8; 32] = sha2::Sha256::digest(&module).into();
    let (_directory, mut ui) = with_modules(b"data", &[("one.hem", &module)]);
    ui.hem.policy = ResourcePolicy {
        module_bytes: 32 << 20,
        total_module_bytes: 96 << 20,
        module_count: 12,
        memory_bytes: 128 << 20,
        address_space_bytes: 512 << 20,
        overrides: vec![ModuleOverride {
            digest,
            module_bytes: Some(48 << 20),
            total_module_bytes: Some(160 << 20),
            module_count: Some(20),
            memory_bytes: Some(256 << 20),
            address_space_bytes: Some(768 << 20),
        }],
    };
    ui.hem.scan(false);
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    let catalog = screen(&mut ui, 100, 30);
    assert!(catalog.contains("one.hem (HEM · Best effort)"), "{catalog}");
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
    let consent = screen(&mut ui, 100, 30);
    assert!(
        consent.contains("limits 48MiB/file · 160MiB total · 20 mods · 256MiB guest"),
        "{consent}"
    );
}

#[cfg(windows)]
#[test]
fn a_grant_names_the_file_hash_and_a_changed_file_asks_again() {
    let first = dll(b"first");
    let (directory, mut ui) = with_modules(b"data", &[("one.hem", &first), ("zz.hem", b"MZ")]);
    ui.hem.scan(false);
    // The rest of the flow does not depend on the host.
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Run the HEM module one.hem?"), "{text}");
    #[cfg(windows)]
    assert!(text.contains("does not contain it"), "{text}");
    #[cfg(not(windows))]
    {
        assert!(text.contains("Status: Best effort"), "{text}");
        assert!(text.contains("No parity or support claim"), "{text}");
        assert!(text.contains("same bounded, restricted"), "{text}");
        assert!(text.contains("wait for your review"), "{text}");
    }
    assert!(
        text.contains("DEP for this load: Disabled (legacy compatibility)"),
        "{text}"
    );
    assert!(!text.contains("Rescan"), "{text}");
    let digest: String = sha2::Sha256::digest(&first)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert!(text.contains(&format!("  {digest}")), "{text}");
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
    key(&mut ui, KeyCode::F(8));
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some("one.hem: not loaded")
    );
    assert!(!directory.path().join("hem-grants.json").exists());

    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Starting { .. })
    ));
    let saved = std::fs::read_to_string(directory.path().join("hem-grants.json")).unwrap();
    assert!(saved.contains("one.hem"), "{saved}");
    if std::env::var_os("HIEWBIE_HEM_HOST").is_none() {
        // No helper: the start fails and the document stays as it was.
        assert!(ui.hem_pending());
        assert!(ui.step_hem());
        assert!(hem_dialog(&mut ui).is_none());
        let error = picker(&mut ui).error.clone().unwrap();
        assert!(error.contains("the document is unchanged"), "{error}");
        assert_eq!(bytes(&mut ui), b"data");
    }
    picker(&mut ui).hem = None;

    // The granted file starts without asking; a changed one asks again.
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Starting { .. })
    ));
    picker(&mut ui).hem = None;
    std::fs::write(
        directory.path().join("Hem").join("one.hem"),
        dll(b"changed"),
    )
    .unwrap();
    key(&mut ui, KeyCode::Enter);
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
    picker(&mut ui).hem = None;

    // A file that is not a 32-bit DLL is refused before any grant.
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::Enter);
    assert!(hem_dialog(&mut ui).is_none());
    let error = picker(&mut ui).error.clone().unwrap();
    assert!(error.starts_with("zz.hem: "), "{error}");
}

#[cfg(unix)]
#[test]
fn portable_loading_is_visible_and_escape_stops_the_helper() {
    let module = dll(b"loading");
    let (directory, mut ui) = with_modules(b"data", &[("slow.hem", &module)]);
    ui.hem.scan(false);
    ui.hem.unavailable = None;
    select_first_module(&mut ui);
    // The loading view is independent of whether this synthetic module has
    // a qualified F11 replay.
    let file = ui.hem.files[0].clone();
    picker(&mut ui).hem = Some(Box::new(HemDialog::Starting {
        file,
        purpose: crate::terminal::hem::Purpose::Run,
        sha256: String::new(),
        started: std::time::Instant::now(),
        shown: 0,
        stage: "Starting the isolated helper".into(),
        loading: None,
        stamp: None,
    }));

    let helper = directory.path().join("slow-helper");
    crate::test_script::write_script(&helper, "#!/bin/sh\nexec sleep 60\n");
    let loading = crate::hem_run::LoadingSession::start(
        &crate::hem_run::Helper::Original(helper),
        &directory.path().join("Hem").join("slow.hem"),
        &[],
        &hiewbie_hem::portable::ResourcePolicy::default(),
    )
    .unwrap();
    match hem_dialog(&mut ui) {
        Some(HemDialog::Starting {
            loading: pending, ..
        }) => *pending = Some(Box::new(loading)),
        _ => panic!("the module is not loading"),
    }

    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Loading slow.hem"), "{text}");
    assert!(text.contains("Starting the isolated helper"), "{text}");
    assert!(text.contains("Elapsed: 0 seconds"), "{text}");
    assert!(text.contains("═ Esc ═"), "{text}");

    let started = std::time::Instant::now();
    key(&mut ui, KeyCode::Esc);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "Escape waited for the helper instead of stopping it"
    );
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some("slow.hem: loading canceled; the document is unchanged")
    );
    assert_eq!(bytes(&mut ui), b"data");
}

/// The helper and the fixture, when Windows CI built them.
fn fixture() -> Option<Vec<u8>> {
    std::env::var_os("HIEWBIE_HEM_HOST")?;
    let module = std::env::var_os("HIEWBIE_HEM_FIXTURE")?;
    Some(std::fs::read(module).unwrap())
}

/// Steps the run until the module asks something, returns, or fails.
fn run_until_settled<S: ByteSource>(ui: &mut Ui<S>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while ui.hem_pending() {
        ui.step_hem();
        assert!(
            std::time::Instant::now() < deadline,
            "the module did not settle"
        );
    }
}

#[test]
fn the_fixture_runs_from_f11_and_its_edit_is_one_undo_step() {
    let Some(module) = fixture() else {
        return;
    };
    let original: Vec<u8> = (0..=255).collect();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    ui.editor
        .dispatch(Command::SelectFileBlock(FileRange {
            offset: FileOffset::new(0x10),
            len: 0x10,
        }))
        .unwrap();
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("XOR the block"), "{text}");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("XOR mask"), "{text}");
    type_text(&mut ui, "A55A");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Proposed edit"), "{text}");
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    let mut expected = original.clone();
    for (index, byte) in expected[0x10..0x20].iter_mut().enumerate() {
        *byte ^= [0xA5, 0x5A][index % 2];
    }
    assert_eq!(bytes(&mut ui), expected);
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(&mut ui), original);
    ui.editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(&mut ui), expected);
}

/// F6 on the fixture loads it once for Info, after the grant, through the
/// helper that runs it (F11-07): its registration, where the helper mapped
/// it (F11-08), and no SDK memory counters before a run. The XOR run then
/// takes one 4096-byte host buffer and frees it, which Info keeps after the
/// helper ends (F11-09). Windows CI runs this with the native and the
/// portable helper.
#[test]
fn info_registers_the_fixture_once_and_keeps_the_counters_of_its_last_run() {
    let Some(module) = fixture() else {
        return;
    };
    let original: Vec<u8> = (0..=255).collect();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::F(6));
    assert!(matches!(
        hem_dialog(&mut ui),
        Some(HemDialog::Consent { .. })
    ));
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    assert!(hem_dialog(&mut ui).is_none());
    let (title, body) = info_box(&mut ui, 100, 35);
    assert_eq!(title, "hiewbie fixture");
    for row in [
        "Tests the hiewbie HEM helper",
        "Hem Version: 1.00   SDK Version: 0.52",
        "Hem2HemGate: Present",
        "Memory stat: N/A",
        "SDK memory:  N/A",
        "Last result: Not run in this session",
    ] {
        assert!(body.iter().any(|line| line == row), "{row}\n{body:#?}");
    }
    // The native helper reports its process's DEP policy, and the
    // portable runtime says that DEP does not apply and that its address
    // is the emulator's.
    let dep = body.iter().find(|row| row.starts_with("DEP:")).unwrap();
    assert_ne!(dep, "DEP:         Unknown", "{body:#?}");
    let label = if dep == "DEP:         N/A (emulated x86 execution)" {
        "Emulator load address: "
    } else {
        "Last load address: "
    };
    let address = body.iter().find(|row| row.starts_with(label)).unwrap();
    assert!(
        address.ends_with(" (historical)") && !address.contains("N/A"),
        "{body:#?}"
    );
    assert!(
        body.iter()
            .any(|row| row == "Metadata:    registered; cached until the file changes"),
        "{body:#?}"
    );
    assert_nothing_says_loaded(&body);
    assert!(
        !body.iter().any(|row| row == "Preferred base: N/A"),
        "{body:#?}"
    );
    assert!(
        !body.iter().any(|row| row.starts_with("Direct execution:")),
        "{body:#?}"
    );
    assert_eq!(bytes(&mut ui), original);
    key(&mut ui, KeyCode::Esc);
    // The registration is kept: Info shows at once.
    key(&mut ui, KeyCode::F(6));
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(info_box(&mut ui, 100, 35).0, "hiewbie fixture");
    key(&mut ui, KeyCode::Esc);

    ui.editor
        .dispatch(Command::SelectFileBlock(FileRange {
            offset: FileOffset::new(0x10),
            len: 0x10,
        }))
        .unwrap();
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    type_text(&mut ui, "A55A");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Proposed edit"), "{text}");
    key(&mut ui, KeyCode::F(8));
    assert!(hem_dialog(&mut ui).is_none());
    key(&mut ui, KeyCode::F(6));
    assert!(hem_dialog(&mut ui).is_none());
    let (_, body) = info_box(&mut ui, 100, 35);
    let at = body
        .iter()
        .position(|row| row.starts_with("Memory stat:"))
        .unwrap_or_else(|| panic!("{body:#?}"));
    assert_eq!(
        body[at..at + 4],
        [
            "Memory stat: balance +0, reallocs 0",
            "SDK memory:  allocs 1, frees 1, live blocks 0 (0 bytes),",
            "             peak 4096 bytes; HEM SDK calls only, not",
            "             process memory",
        ]
    );
    assert_eq!(body.last().unwrap(), "Last result: OK");
    assert_eq!(bytes(&mut ui), original);
}

/// A copy of the fixture that registers only its Hem2Hem gate is a peer, as
/// the SDK sample TWO is (F11-10): Info shows its registration and says why
/// it cannot run on its own, with no load error. Enter loads it and runs
/// nothing. Windows CI runs this with the native and the portable helper.
#[test]
fn a_hem2hem_only_fixture_registers_as_a_peer_and_runs_nothing() {
    let Some(mut module) = fixture() else {
        return;
    };
    let marker = module
        .windows(14)
        .position(|window| window == b"hiewbie-peer-0")
        .expect("the fixture's peer marker");
    module[marker + 13] = b'1';
    let original = b"a peer leaves this document unchanged".to_vec();
    let (_directory, mut ui) = with_modules(&original, &[("peer.hem", &module)]);
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::F(6));
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    assert!(hem_dialog(&mut ui).is_none());
    let (title, body) = info_box(&mut ui, 100, 35);
    assert_eq!(title, "hiewbie peer");
    let at = body
        .iter()
        .position(|row| row.starts_with("Hem2HemGate:"))
        .unwrap_or_else(|| panic!("{body:#?}"));
    assert_eq!(
        body[at..at + 2],
        [
            "Hem2HemGate: Present",
            "Direct execution: unavailable (Hem2Hem-only module)",
        ]
    );
    assert_eq!(body.last().unwrap(), "Last result: Not run in this session");
    assert!(
        !body.iter().any(|row| row.starts_with("Load error:")),
        "{body:#?}"
    );
    key(&mut ui, KeyCode::Esc);

    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some(
            "peer.hem: hiewbie peer: it serves other HEM modules through Hem2Hem and has \
             no entry point to run on its own; the document is unchanged"
        )
    );
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn one_f11_run_may_show_two_module_prompts_in_sequence() {
    let Some(module) = fixture() else {
        return;
    };
    let original = b"two prompts leave this document unchanged".to_vec();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    for _ in 1..25 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let first = screen(&mut ui, 100, 30);
    assert!(first.contains("First prompt in one invocation"), "{first}");

    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let second = screen(&mut ui, 100, 30);
    assert!(
        second.contains("Second prompt in one invocation"),
        "{second}"
    );
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    assert_eq!(bytes(&mut ui), original);
}

/// The color and underline of the cell that shows byte `index` of the Hex
/// row whose address is `row`, such as `00000040:` or `.00400030:`.
fn hex_cell<S: ByteSource>(
    ui: &mut Ui<S>,
    row: &str,
    index: usize,
) -> (ratatui::style::Color, bool) {
    let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    let line = |y: u16| -> String { (0..80).map(|x| buffer[(x, y)].symbol()).collect() };
    let (x, y) = (0..25)
        .find_map(|y| {
            let line = line(y);
            let at = line.find(row)?;
            // Two spaces follow the address, three columns each byte.
            let column = line[..at].chars().count() + row.chars().count() + 2;
            Some((column + 3 * index, y))
        })
        .unwrap_or_else(|| panic!("{row} is not shown"));
    let cell = &buffer[(x as u16, y)];
    let underlined = cell.modifier.contains(ratatui::style::Modifier::UNDERLINED);
    (cell.fg, underlined)
}

/// Closes the review and then the catalog it returns to.
fn close_review<S: ByteSource>(ui: &mut Ui<S>) {
    key(ui, KeyCode::Esc);
    assert!(hem_dialog(ui).is_none());
    key(ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
}

/// Runs the fixture's eighth item, which names the cursor at 0x40, comments
/// the next byte, names 0x42 by its local address and colors four bytes, and
/// returns the review's text.
fn label_with_the_fixture<S: ByteSource>(ui: &mut Ui<S>) -> String {
    ui.editor
        .dispatch(Command::GotoFileTarget(FileOffset::new(0x40)))
        .unwrap();
    select_first_module(ui);
    key(ui, KeyCode::Enter);
    if matches!(hem_dialog(ui), Some(HemDialog::Consent { .. })) {
        alt(ui, KeyCode::F(5));
    }
    run_until_settled(ui);
    for _ in 1..8 {
        key(ui, KeyCode::Down);
    }
    key(ui, KeyCode::Enter);
    run_until_settled(ui);
    let text = screen(ui, 100, 30);
    assert!(text.contains("Got fixture name"), "{text}");
    key(ui, KeyCode::Enter);
    run_until_settled(ui);
    screen(ui, 100, 30)
}

#[test]
fn names_and_colors_of_the_fixture_show_at_once_and_f4_keeps_them() {
    use ratatui::style::Color;
    let Some(module) = fixture() else {
        return;
    };
    let original: Vec<u8> = (0..=255).collect();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let row = "00000040:";
    // The cursor stays on the first byte, so the others show the marks.
    let cells = |ui: &mut Ui<MemorySource>| -> Vec<_> {
        (1..5).map(|index| hex_cell(ui, row, index)).collect()
    };
    let plain = cells(&mut ui)[3];
    assert!(!plain.1);

    // Closing the review leaves the marks in the views and keeps nothing.
    let text = label_with_the_fixture(&mut ui);
    assert!(
        text.contains("2 names, 1 comments, 1 colored ranges (shown)"),
        "{text}"
    );
    assert!(text.contains("3Clear") && text.contains("4Keep"), "{text}");
    close_review(&mut ui);
    // Cyan is also the color of the Hex body, so the underline shows the
    // marks there.
    let marked = (Color::LightCyan, true);
    assert_eq!(plain, (Color::LightCyan, false));
    assert_eq!(cells(&mut ui), [marked, marked, marked, plain]);
    assert!(ui.editor.annotations().entries().is_empty());
    assert!(!ui.annotation_visit.dirty);

    // F4 keeps the names and the color; after F3 the kept color shows alone.
    let text = label_with_the_fixture(&mut ui);
    assert!(text.contains("3Clear") && text.contains("4Keep"), "{text}");
    key(&mut ui, KeyCode::F(4));
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("Added 2 names, 1 comment and 1 colored range"),
        "{text}"
    );
    assert!(text.contains("(kept)"), "{text}");
    assert!(
        text.contains("3Clear") && text.contains("4Remove"),
        "{text}"
    );
    assert!(ui.annotation_visit.dirty);
    key(&mut ui, KeyCode::F(3));
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("3Show") && text.contains("4Remove"), "{text}");
    close_review(&mut ui);
    let at = FileOffset::new;
    let colors: Vec<_> = (0x41..0x45)
        .map(|offset| ui.editor.annotation_color(at(offset)))
        .collect();
    let cyan = Some(hiewbie_core::annotations::MarkColor::Cyan.into());
    assert_eq!(colors, [cyan, cyan, cyan, None]);
    let kept = (Color::Black, false);
    assert_eq!(cells(&mut ui), [kept, kept, kept, plain]);
    let owners: Vec<_> = ui
        .editor
        .annotations()
        .entries()
        .iter()
        .map(|entry| entry.owner.as_deref().unwrap_or("-").to_owned())
        .collect();
    assert_eq!(owners.len(), 4);
    assert!(
        owners.iter().all(|owner| owner.starts_with("hem:")),
        "{owners:?}"
    );

    // The same results again remove what F4 kept, and F3 the marks.
    label_with_the_fixture(&mut ui);
    key(&mut ui, KeyCode::F(4));
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("Removed 2 names, 1 comment and 1 colored range"),
        "{text}"
    );
    key(&mut ui, KeyCode::F(3));
    close_review(&mut ui);
    assert_eq!(cells(&mut ui), [plain; 4]);
    assert!(ui.editor.annotations().entries().is_empty());
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn a_stopped_module_leaves_the_document_and_the_next_run_works() {
    let Some(module) = fixture() else {
        return;
    };
    let original = b"0123456789abcdef".to_vec();
    let (_directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    // Item 7 sleeps without calling the host.
    for _ in 0..6 {
        key(&mut ui, KeyCode::Down);
    }
    key(&mut ui, KeyCode::Enter);
    for _ in 0..5 {
        ui.step_hem();
    }
    assert!(ui.hem_pending());
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    // On Windows the module shared the console, so the next frame repaints it all.
    assert_eq!(ui.hem.repaint, cfg!(windows));
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("you stopped the module"), "{text}");
    key(&mut ui, KeyCode::Esc);
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(bytes(&mut ui), original);

    // The next run loads a fresh helper; the menu answers Esc.
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("XOR the block"), "{text}");
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    assert!(!ui.hem_pending());
    assert_eq!(bytes(&mut ui), original);
}

/// Runs the fixture's Hem2Hem item from F11 and asks for `wanted`; the
/// first module row is the fixture.
fn call_from_f11<S: ByteSource>(ui: &mut Ui<S>, wanted: &str) {
    select_first_module(ui);
    key(ui, KeyCode::Enter);
    if matches!(hem_dialog(ui), Some(HemDialog::Consent { .. })) {
        alt(ui, KeyCode::F(5));
    }
    run_until_settled(ui);
    for _ in 1..6 {
        key(ui, KeyCode::Down);
    }
    key(ui, KeyCode::Enter);
    run_until_settled(ui);
    type_text(ui, wanted);
    key(ui, KeyCode::Enter);
    run_until_settled(ui);
}

#[test]
fn a_module_in_the_folder_serves_hem2hem_after_the_user_allows_it() {
    let Some(module) = fixture() else {
        return;
    };
    let mut peer = module.clone();
    let at = peer
        .windows(16)
        .position(|window| window == b"hiewbie fixture\0")
        .unwrap();
    peer[at..at + 16].copy_from_slice(b"hiewbie peer\0\0\0\0");
    let original = b"0123456789abcdef".to_vec();
    let (_directory, mut ui) = with_modules(
        &original,
        &[("fixture.hem", &module), ("hiewbie peer.hem", &peer)],
    );

    // Refused, the request gets "not found".
    call_from_f11(&mut ui, "hiewbie peer");
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("asks for the module \"hiewbie peer\""),
        "{text}"
    );
    assert!(text.contains("Load hiewbie peer.hem as a peer?"), "{text}");
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("No gate for hiewbie peer (-11)"), "{text}");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("which is not loaded"), "{text}");
    key(&mut ui, KeyCode::Esc);
    assert!(hem_dialog(&mut ui).is_none());

    // Loaded once, the peer answers through its own handle.
    call_from_f11(&mut ui, "hiewbie peer");
    key(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("hiewbie peer answered 16 from handle 2"),
        "{text}"
    );
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    assert!(ui.dialog.is_none());

    // Always allowed, the next run loads it without asking.
    call_from_f11(&mut ui, "hiewbie peer");
    alt(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    call_from_f11(&mut ui, "HIEWBIE PEER");
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("HIEWBIE PEER answered 16 from handle 2"),
        "{text}"
    );
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);

    // No file has the name: "not found" and a note.
    call_from_f11(&mut ui, "nobody");
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("No gate for nobody (-11)"), "{text}");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("no file in the Hem folder"), "{text}");
    assert_eq!(bytes(&mut ui), original);
}

#[test]
fn calcluator_from_f11_loads_sciview_and_hiewlua_from_the_folder() {
    let (Some(calcluator), Some(sciview), Some(hiewlua)) = (
        reference_input(
            "HIEWBIE_HEM_CALCLUATOR",
            "fac60d8d8272d083bc11d4a03e7c0ee5a08c1e4e8170e109107b8579de716008",
        ),
        reference_input(
            "HIEWBIE_HEM_SCIVIEW",
            "ddf33745ecae73e7b1c4ceb0db2421b44e84cea3bb2e3f4c97536d59c1285d1d",
        ),
        reference_input(
            "HIEWBIE_HEM_HIEWLUA",
            "a9b738737c8a6a57ffe89718a0c4fcc92cbd0acb1e8f380e77a4241fa892a4f6",
        ),
    ) else {
        return;
    };
    let original = b"0123456789abcdef".to_vec();
    let (_directory, mut ui) = with_modules(
        &original,
        &[
            ("CalcLuator.hem", &calcluator),
            ("HiewLua.hem", &hiewlua),
            ("SciView.hem", &sciview),
        ],
    );
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(5));
    // HIEW has every module of its folder loaded; F11 asks before it loads
    // each peer that CalcLuator asks for.
    for peer in ["SciView", "HiewLua"] {
        run_until_settled(&mut ui);
        let text = screen(&mut ui, 120, 30);
        assert!(
            text.contains(&format!("Load {peer}.hem as a peer?")),
            "{text}"
        );
        key(&mut ui, KeyCode::F(5));
    }
    // SciView then opens its graphical window, which no one closes here.
    for _ in 0..10 {
        ui.step_hem();
    }
    assert!(ui.hem_pending());
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    let text = screen(&mut ui, 120, 30);
    assert!(text.contains("you stopped the module"), "{text}");
    assert!(!text.contains("which is not loaded"), "{text}");
}

#[test]
fn a_module_that_changes_the_file_on_disk_ends_with_a_reload() {
    let Some(module) = fixture() else {
        return;
    };
    let original = b"0123456789abcdef".to_vec();
    let (directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    let file = directory.path().join("open.bin");
    std::fs::write(&file, &original).unwrap();
    ui.source_path = file.clone();
    ui.label = file.to_string_lossy().into_owned();
    // Item 14 changes the file through a mapped view and asks for a reload,
    // as CheckSumAdjust does; item 15 changes it and says nothing.
    for (item, byte) in [(14, 0xA5), (15, 0x5A)] {
        select_first_module(&mut ui);
        key(&mut ui, KeyCode::Enter);
        if matches!(hem_dialog(&mut ui), Some(HemDialog::Consent { .. })) {
            alt(&mut ui, KeyCode::F(5));
        }
        run_until_settled(&mut ui);
        for _ in 1..item {
            key(&mut ui, KeyCode::Down);
        }
        key(&mut ui, KeyCode::Enter);
        run_until_settled(&mut ui);
        let text = screen(&mut ui, 120, 30);
        assert!(text.contains("Closing this reads the file again"), "{text}");
        assert!(text.contains("changed the file on disk itself"), "{text}");
        assert_eq!(std::fs::read(&file).unwrap()[0], byte);
        assert!(matches!(
            key(&mut ui, KeyCode::Esc),
            UiAction::NavigateFile(FileNavigation::Reload)
        ));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);
    }
}

#[test]
fn a_module_that_writes_a_large_file_through_a_view_ends_with_a_reload() {
    let Some(module) = fixture() else {
        return;
    };
    let original = b"0123456789abcdef".to_vec();
    let (directory, mut ui) = with_modules(&original, &[("fixture.hem", &module)]);
    // Past the 64 MiB that are hashed, so that the watch has to see it.
    let file = directory.path().join("open.bin");
    std::fs::write(&file, &original).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len((64 << 20) + 4096)
        .unwrap();
    ui.source_path = file.clone();
    ui.label = file.to_string_lossy().into_owned();
    let start = |file: &std::path::Path| {
        use std::io::Read;
        let mut bytes = [0; 2];
        std::fs::File::open(file)
            .unwrap()
            .read_exact(&mut bytes)
            .unwrap();
        bytes
    };
    let run = |ui: &mut Ui<MemorySource>, item: usize| {
        select_first_module(ui);
        key(ui, KeyCode::Enter);
        if matches!(hem_dialog(ui), Some(HemDialog::Consent { .. })) {
            alt(ui, KeyCode::F(5));
        }
        run_until_settled(ui);
        for _ in 1..item {
            key(ui, KeyCode::Down);
        }
        key(ui, KeyCode::Enter);
        run_until_settled(ui);
    };
    // Item 14 writes A5 through a view and asks for a reload; item 19 writes
    // through the gateway, then C3 through a view, and asks for nothing.
    for (item, byte) in [(14, 0xA5), (19, 0xC3)] {
        run(&mut ui, item);
        let text = screen(&mut ui, 120, 30);
        assert!(text.contains("changed the file on disk itself"), "{text}");
        assert!(text.contains("Closing this reads the file again"), "{text}");
        assert!(!text.contains("Proposed edit"), "{text}");
        if item == 19 {
            assert!(text.contains("its writes were dropped"), "{text}");
        }
        assert_eq!(start(&file), [byte, b'1']);
        assert!(matches!(
            key(&mut ui, KeyCode::Esc),
            UiAction::NavigateFile(FileNavigation::Reload)
        ));
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), original);
    }
    // A run that only labels leaves the file alone, and the review says so.
    ui.editor
        .dispatch(Command::GotoFileTarget(FileOffset::new(4)))
        .unwrap();
    run(&mut ui, 8);
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 120, 30);
    assert!(text.contains("names"), "{text}");
    assert!(!text.contains("on disk"), "{text}");
    assert!(!text.contains("Closing this reads"), "{text}");
}

/// A supplied reference module or generated input pinned by SHA-256.
/// Qualification jobs require all named files before selecting the tests.
fn reference_input(variable: &str, sha256: &str) -> Option<Vec<u8>> {
    std::env::var_os("HIEWBIE_HEM_HOST")?;
    let input = std::fs::read(std::env::var_os(variable)?).unwrap();
    let digest: String = sha2::Sha256::digest(&input)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(digest, sha256, "{variable} names another file");
    Some(input)
}

/// A PE32 executable with one section of code, as small as a parser accepts.
fn generated_pe() -> Vec<u8> {
    let mut bytes = vec![0u8; 0x400];
    let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
    put(0, b"MZ");
    put(0x3C, &0x40u32.to_le_bytes());
    put(0x40, b"PE\0\0");
    // COFF: i386, one section, the PE32 optional header, an executable.
    put(0x44, &0x014Cu16.to_le_bytes());
    put(0x46, &1u16.to_le_bytes());
    put(0x54, &0xE0u16.to_le_bytes());
    put(0x56, &0x0102u16.to_le_bytes());
    let optional = 0x58;
    // The magic, sizes, entry, base, alignments, versions, image and stack.
    for (at, value) in [
        (0, 0x010B),
        (4, 0x200),
        (16, 0x1000),
        (20, 0x1000),
        (28, 0x0040_0000),
        (32, 0x1000),
        (36, 0x200),
        (40, 4),
        (48, 4),
        (56, 0x2000),
        (60, 0x200),
        (72, 0x0010_0000),
        (76, 0x1000),
        (80, 0x0010_0000),
        (84, 0x1000),
        (92, 16),
    ] {
        put(optional + at, &u32::to_le_bytes(value));
    }
    // A console program; the 16-bit fields above fit in the low halves.
    put(optional + 68, &3u16.to_le_bytes());
    let section = optional + 0xE0;
    put(section, b".text\0\0\0");
    for (at, value) in [
        (8, 0x10),
        (12, 0x1000),
        (16, 0x200),
        (20, 0x200),
        (36, 0x6000_0020),
    ] {
        put(section + at, &u32::to_le_bytes(value));
    }
    put(0x200, &[0x33, 0xC0, 0xC3]);
    bytes
}

/// Runs kiewtai's MicrosoftPe parser, item 69 of its menu, and leaves each
/// window it shows with Escape until the review comes.
fn parse_with_kiewtai<S: ByteSource>(ui: &mut Ui<S>, _portable_status: &str) -> String {
    ui.editor
        .dispatch(Command::GotoFileTarget(FileOffset::new(0)))
        .unwrap();
    select_first_module(ui);
    key(ui, KeyCode::Enter);
    if matches!(hem_dialog(ui), Some(HemDialog::Consent { .. })) {
        #[cfg(not(windows))]
        {
            let consent = screen(ui, 120, 30);
            assert!(consent.contains(_portable_status), "{consent}");
        }
        alt(ui, KeyCode::F(5));
    }
    run_until_settled(ui);
    for _ in 1..69 {
        key(ui, KeyCode::Down);
    }
    let text = screen(ui, 100, 30);
    assert!(text.contains("MicrosoftPe"), "{text}");
    key(ui, KeyCode::Enter);
    for _ in 0..8 {
        run_until_settled(ui);
        if matches!(hem_dialog(ui), Some(HemDialog::Review(_))) {
            break;
        }
        key(ui, KeyCode::Esc);
    }
    screen(ui, 120, 30)
}

#[test]
fn kiewtai_from_f11_colors_the_fields_of_a_generated_pe_in_the_views() {
    use hiewbie_core::annotations::MarkColor;
    use ratatui::style::Color;
    let Some(module) = reference_input(
        "HIEWBIE_HEM_KIEWTAI",
        "defa2cb1acd2cc71ff94483f3f6587a2277a4caac594fa118c13522acdb63ab3",
    ) else {
        return;
    };
    let pe = generated_pe();
    let (_directory, mut ui) = with_modules(&pe, &[("kiewtai.hem", &module)]);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    let text = parse_with_kiewtai(&mut ui, "Status: Qualified");
    assert!(text.contains("colored ranges (shown)"), "{text}");
    // Its fields alternate between white and light blue backgrounds, which
    // become yellow and cyan. The MZ signature that it checks has no color.
    let at = FileOffset::new;
    let field = |ui: &Ui<MemorySource>, offset| ui.editor.extension_color(at(offset));
    let (cyan, yellow) = (Some(MarkColor::Cyan), Some(MarkColor::Yellow));
    for (offsets, color) in [
        (0..2, None),
        (2..0x3C, cyan),
        (0x3C..0x40, yellow),
        (0x40..0x46, cyan),
        (0x46..0x48, yellow),
    ] {
        for offset in offsets {
            assert_eq!(field(&ui, offset), color, "{offset:X}");
        }
    }
    assert_eq!(
        ui.editor.extension_label(at(0x3C)),
        Some(("hem:Kiewtai", "MicrosoftPe.mz.ofsPe"))
    );
    // Closed without F4, the fields stay underlined in their colors.
    close_review(&mut ui);
    ui.editor.dispatch(Command::GotoFileTarget(at(0))).unwrap();
    // Hex shows the headers of an executable at their virtual addresses.
    let row = ".00400030:";
    assert_eq!(hex_cell(&mut ui, row, 0x0B), (Color::LightCyan, true));
    assert_eq!(hex_cell(&mut ui, row, 0x0C), (Color::LightYellow, true));
    assert_eq!(
        hex_cell(&mut ui, ".00400000:", 1),
        (Color::LightCyan, false)
    );
    assert!(ui.editor.annotations().entries().is_empty());

    // Run again, F4 keeps the comments and colors, and the kept colors
    // show without underline.
    parse_with_kiewtai(&mut ui, "Status: Qualified");
    key(&mut ui, KeyCode::F(4));
    let text = screen(&mut ui, 120, 30);
    assert!(text.contains("(kept)"), "{text}");
    close_review(&mut ui);
    ui.editor.dispatch(Command::GotoFileTarget(at(0))).unwrap();
    assert_eq!(ui.editor.annotation_color(at(0x3C)), yellow.map(Into::into));
    assert_eq!(hex_cell(&mut ui, row, 0x0B), (Color::Black, false));
    assert_eq!(hex_cell(&mut ui, row, 0x0C), (Color::LightYellow, false));
    assert!(ui.annotation_visit.dirty);
    assert_eq!(bytes(&mut ui), pe);
}

#[cfg(not(windows))]
#[test]
fn a_byte_distinct_kiewtai_copy_runs_as_best_effort_in_f11() {
    let Some(mut module) = reference_input(
        "HIEWBIE_HEM_KIEWTAI",
        "defa2cb1acd2cc71ff94483f3f6587a2277a4caac594fa118c13522acdb63ab3",
    ) else {
        return;
    };
    // A PE overlay byte changes the artifact identity without changing code.
    module.push(0);
    let pe = generated_pe();
    let (_directory, mut ui) = with_modules(&pe, &[("kiewtai-copy.hem", &module)]);
    ui.editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    select_first_module(&mut ui);
    let catalog = screen(&mut ui, 100, 30);
    assert!(
        catalog.contains("kiewtai-copy.hem (HEM · Best effort)"),
        "{catalog}"
    );
    key(&mut ui, KeyCode::Esc);
    let review = parse_with_kiewtai(&mut ui, "Status: Best effort");
    assert!(review.contains("colored ranges (shown)"), "{review}");
    close_review(&mut ui);
    assert_eq!(bytes(&mut ui), pe);
}

#[test]
fn xorblock_from_f11_xors_the_block_with_the_entered_mask() {
    let Some(module) = reference_input(
        "HIEWBIE_HEM_XORBLOCK",
        "b11f2422f3f326afb1274615aa7da22e889f38505510cfa87cb3122b8eafc54c",
    ) else {
        return;
    };
    let original: Vec<u8> = (0..=255).collect();
    let (_directory, mut ui) = with_modules(&original, &[("XorBlock.hem", &module)]);
    ui.editor
        .dispatch(Command::SelectFileBlock(FileRange {
            offset: FileOffset::new(0x10),
            len: 0x10,
        }))
        .unwrap();
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("Xor mask"), "{text}");
    assert!(text.contains("(text)"), "{text}");
    key(&mut ui, KeyCode::Tab);
    assert!(screen(&mut ui, 100, 30).contains("(hex)"));
    type_text(&mut ui, "FF");
    key(&mut ui, KeyCode::Enter);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("-16 +16 bytes in 1 range, 00000010-0000001F"),
        "{text}"
    );
    let mut expected = original.clone();
    for byte in &mut expected[0x10..0x20] {
        *byte ^= 0xFF;
    }
    check_reviewed_edit(&mut ui, &original, &expected);
    // F6 Info keeps the registration the module gave when it loaded. HIEW
    // 8.63 shows 1.00, SDK 0.35, Hex  Code  (Block Only) and the kinds
    // Disk to ELF for the same file.
    let path = ui.hem.files[0].path.clone();
    let registration = ui.hem.registration(&path).expect("the registration");
    assert_eq!(registration.short_name, "Xor block");
    assert_eq!(registration.version, (1, 0));
    assert_eq!(registration.sdk, (0, 35));
    assert_eq!(registration.flags, 0x8000_1FDE);
    assert!(!registration.hem2hem);
    assert!(registration.load_address.is_some());
    assert_eq!(ui.hem.result(&path), Some("OK"));
    // HIEW 8.63 shows `Memory stat: balance +0, reallocs 0` after the run.
    let memory = ui
        .hem
        .facts(&path)
        .and_then(|facts| facts.memory)
        .expect("the SDK memory counters of the run");
    assert_eq!(
        (memory.balance(), memory.reallocations),
        (0, 0),
        "{memory:?}"
    );
    // The helper reported DEP with the registration: the portable runtime
    // has none, and the native helper read its own policy back.
    let dep = ui.hem.facts(&path).and_then(|facts| facts.dep);
    if cfg!(windows) {
        assert!(dep.is_some_and(|dep| dep != wire::Dep::Unknown), "{dep:?}");
    } else {
        assert_eq!(dep, Some(wire::Dep::NotApplicable));
    }
}

fn check_reviewed_edit(ui: &mut Ui<MemorySource>, original: &[u8], expected: &[u8]) {
    assert_eq!(bytes(ui), original);
    assert!(!ui.editor.document().is_dirty());
    key(ui, KeyCode::F(5));
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(ui), expected);
    assert!(ui.editor.document().is_dirty());
    ui.editor.dispatch(Command::Undo).unwrap();
    assert_eq!(bytes(ui), original);
    assert!(!ui.editor.document().is_dirty());
    ui.editor.dispatch(Command::Redo).unwrap();
    assert_eq!(bytes(ui), expected);
    assert!(ui.editor.document().is_dirty());
}

#[test]
fn a_canceled_xorblock_asks_for_a_reload_but_the_unchanged_file_is_kept() {
    let Some(module) = reference_input(
        "HIEWBIE_HEM_XORBLOCK",
        "b11f2422f3f326afb1274615aa7da22e889f38505510cfa87cb3122b8eafc54c",
    ) else {
        return;
    };
    let original: Vec<u8> = (0..=255).collect();
    let (directory, mut ui) = with_modules(&original, &[("XorBlock.hem", &module)]);
    let file = directory.path().join("open.bin");
    std::fs::write(&file, &original).unwrap();
    ui.source_path = file;
    ui.editor
        .dispatch(Command::SelectFileBlock(FileRange {
            offset: FileOffset::new(0x10),
            len: 0x10,
        }))
        .unwrap();
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    // XorBlock returns the reload flag even on cancel. An unchanged file
    // should take us straight back to the editor without a review.
    assert!(screen(&mut ui, 100, 30).contains("Xor mask"));
    key(&mut ui, KeyCode::Esc);
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(
        text.contains("Xor block: completed; the document is unchanged"),
        "{text}"
    );
    assert!(!text.contains("reads the file again"), "{text}");
    assert!(ui.dialog.is_none());
    assert_eq!(bytes(&mut ui), original);
    assert!(!ui.editor.document().is_dirty());
    assert_eq!(std::fs::read(&ui.source_path).unwrap(), original);
}

#[test]
fn pe_entry_point_here_from_f11_moves_the_entry_point_after_its_question() {
    check_pe_entry_point('y');
}

#[test]
fn declining_pe_entry_point_here_keeps_the_file_clean() {
    check_pe_entry_point('n');
}

fn check_pe_entry_point(answer: char) {
    let Some(module) = reference_input(
        "HIEWBIE_HEM_PEENTRY",
        "8b8c67b8f59d6b814ce1b4b5838f7dc6a064f08186e3a18508e2196bd77f7b47",
    ) else {
        return;
    };
    // Use the same generated input as the CLI, browser and licensed reference.
    // A copy of the helper varies by toolchain and may not even be a PE file.
    let program = reference_input(
        "HIEWBIE_HEM_PE_INPUT",
        "e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829",
    )
    .expect("set HIEWBIE_HEM_PE_INPUT to hem_windows_reference.pe_input()");
    let (_directory, mut ui) = with_modules(&program, &[("PeEntryPointHere.hem", &module)]);
    ui.dispatch(Command::SetMode(ViewMode::Code));
    ui.dispatch(Command::Goto(FileOffset::new(0x500)));
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Enter);
    key(&mut ui, KeyCode::F(5));
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    assert!(text.contains("PE EP Here"), "{text}");
    assert!(text.contains("Do set entrypoint here ? [y/n]"), "{text}");
    key(&mut ui, KeyCode::Char(answer));
    run_until_settled(&mut ui);
    let text = screen(&mut ui, 100, 30);
    if answer == 'n' {
        assert!(text.contains("the document is unchanged"), "{text}");
        assert!(ui.dialog.is_none());
        assert_eq!(bytes(&mut ui), program);
        assert!(!ui.editor.document().is_dirty());
        return;
    }
    assert!(
        text.contains("-1 +1 bytes in 1 range, 000000A9-000000A9"),
        "{text}"
    );
    let mut expected = program.clone();
    expected[0xA8..0xAC].copy_from_slice(&0x1100u32.to_le_bytes());
    check_reviewed_edit(&mut ui, &program, &expected);
}

/// HIEW 8.63 runs a module with F11 and its letter from `hemkeys.ini`.
#[test]
fn a_letter_runs_the_module_as_enter_on_its_row_does() {
    let module = dll(b"letter");
    let (directory, mut ui) =
        with_modules(b"data", &[("Block.hem", &module), ("goto.hem", &module)]);
    let keys = directory.path().join("Hem/hemkeys.ini");
    std::fs::write(
        &keys,
        "[HemKeys 7.45]\r\nw: BLOCK.HEM\r\n; comment\r\n\r\nv: GOT\r\n",
    )
    .unwrap();
    ui.hem.scan(false);
    ui.hem.unavailable = None;
    key(&mut ui, KeyCode::F(11));
    assert_eq!(picker(&mut ui).error, None);
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("•W Block.hem"), "{list}");
    assert!(list.contains("•V goto.hem"), "{list}");

    // The question about the file comes as with Enter, for both letter cases.
    for letter in ['v', 'V'] {
        key(&mut ui, KeyCode::Char(letter));
        assert!(matches!(
            hem_dialog(&mut ui),
            Some(HemDialog::Consent {
                purpose: crate::terminal::hem::Purpose::Run,
                ..
            })
        ));
        assert!(screen(&mut ui, 100, 30).contains("goto.hem"));
        key(&mut ui, KeyCode::Esc);
        assert!(hem_dialog(&mut ui).is_none());
    }
    // A letter without an entry does nothing.
    let before = picker(&mut ui).selected_row();
    key(&mut ui, KeyCode::Char('x'));
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(picker(&mut ui).selected_row(), before);

    // F4 reads a changed file. The first line with a letter keeps it.
    std::fs::write(
        &keys,
        "[HemKeys 7.45]\ng: got\nG: block\nx: goto\nz: missing.hem\n",
    )
    .unwrap();
    key(&mut ui, KeyCode::F(4));
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some("hemkeys.ini (line 3): Key collision, and 2 more")
    );
    ui.hem.unavailable = None;
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains("•G goto.hem"), "{list}");
    assert!(list.contains("•  Block.hem"), "{list}");

    // An unloaded module stays unloaded.
    select_first_module(&mut ui);
    key(&mut ui, KeyCode::Down);
    key(&mut ui, KeyCode::F(9));
    key(&mut ui, KeyCode::Char('g'));
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some("Not loaded; F10 loads it")
    );

    std::fs::write(&keys, "g: GOT\n").unwrap();
    key(&mut ui, KeyCode::F(4));
    assert_eq!(
        picker(&mut ui).error.as_deref(),
        Some("hemkeys.ini (line 1): Invalid header")
    );
}

#[test]
fn a_letter_shows_a_hidden_module_and_says_why_it_cannot_run() {
    let (directory, mut ui) = with_modules(b"data", &[("broken.hem", b"no module")]);
    std::fs::write(
        directory.path().join("Hem/hemkeys.ini"),
        "[HemKeys 7.45]\nb: broken\n",
    )
    .unwrap();
    key(&mut ui, KeyCode::F(11));
    // As on a computer without the HEM host, also where the tests have one.
    ui.hem.unavailable = Some("No HEM host".into());
    assert!(!screen(&mut ui, 80, 25).contains("broken.hem"));
    key(&mut ui, KeyCode::Char('b'));
    let list = screen(&mut ui, 80, 25);
    assert!(list.contains(" B broken.hem"), "{list}");
    assert!(hem_dialog(&mut ui).is_none());
    assert_eq!(picker(&mut ui).error.as_deref(), Some("No HEM host"));
}
