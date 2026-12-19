//! H21 generated legacy images. Every offset is a physical file position.
use super::*;
use crate::terminal::analysis::AnalysisPage;
use hiewbie_core::capabilities::{self, Status};
use hiewbie_core::formats::BinaryFormat;

fn page(app: &Ui<MemorySource>) -> Option<AnalysisPage> {
    match &app.dialog {
        Some(Dialog::Analysis(dialog)) => Some(dialog.page),
        _ => None,
    }
}

fn check_round_trip(
    image: &[u8],
    format: BinaryFormat,
    capability: &str,
    child_key: KeyCode,
    child: AnalysisPage,
    entry: usize,
) {
    let contract = capabilities::current().require(capability).unwrap();
    assert_eq!(contract.status, Status::Limited);
    assert!(!contract.limitations.is_empty());
    for (width, height) in [(80, 25), (100, 35)] {
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut app = ui(image);
            assert_eq!(app.editor.executable().unwrap().format, format);
            app.dispatch(Command::SetMode(mode));
            app.dispatch(Command::Goto(FileOffset::new(0x10)));
            screen(&mut app, width, height);
            let top = app.top;
            let order = app.editor.navigation_order();
            let profile = app.editor.decode_context();
            key(&mut app, KeyCode::F(8));
            assert_eq!(page(&app), Some(AnalysisPage::Overview));
            key(&mut app, child_key);
            assert_eq!(page(&app), Some(child), "{format:?} {child_key:?}");
            screen(&mut app, width, height);
            key(&mut app, KeyCode::Esc);
            if format != BinaryFormat::Mz {
                assert_eq!(page(&app), Some(AnalysisPage::Overview));
                key(&mut app, KeyCode::Esc);
            }
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.navigation_order(), order);
            assert_eq!(app.editor.cursor().get(), 0x10);
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(5));
            assert!(app.dialog.is_none(), "{format:?} F5");
            assert_eq!(app.editor.cursor().get(), entry as u64, "{format:?}");
            screen(&mut app, width, height);
            key(&mut app, KeyCode::Backspace);
            assert_eq!(app.editor.cursor().get(), 0x10, "{format:?} {mode:?}");
            assert_eq!(app.editor.mode(), mode);
            assert_eq!(app.editor.decode_context(), profile);
            assert_eq!(app.top, top);
            assert_unchanged(&mut app, image);
        }
    }

    // Keep signatures intact but cut the fixed header short. The MZ prefix of
    // an NE, LE or LX image must itself be incomplete to force raw fallback.
    let prefix = &image[..match format {
        BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk => 129,
        BinaryFormat::Te32 | BinaryFormat::Te64 => 39,
        _ => 24,
    }];
    let mut raw = ui(prefix);
    assert!(raw.editor.executable().is_none(), "{format:?}");
    raw.dispatch(Command::Goto(FileOffset::new(3)));
    let order = raw.editor.navigation_order();
    key(&mut raw, KeyCode::F(8));
    let window = screen(&mut raw, 100, 35);
    if matches!(format, BinaryFormat::Te32 | BinaryFormat::Te64) {
        // A recognized TE keeps its window over the stored bytes (HDR-05).
        assert!(window.contains("Stripped size"), "{window}");
        assert!(window.contains("truncated or out-of-range"), "{window}");
    } else if matches!(
        format,
        BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk
    ) {
        // So does a NetWare module; its texts are not stored.
        assert!(window.contains("Description: ??"), "{window}");
        assert!(window.contains("truncated or out-of-range"), "{window}");
    } else if prefix.starts_with(b"MZ") || prefix.starts_with(b"ZM") {
        // So does the MZ prefix of a DOS, NE, LE or LX image, in HIEW's MZ
        // window; the relocation table address is not stored.
        assert!(window.contains("Paragraphs in header"), "{window}");
        assert!(
            window.contains("Relocations table address           ????"),
            "{window}"
        );
    } else {
        assert!(window.contains("executable metadata is unavailable"));
    }
    key(&mut raw, KeyCode::F(5));
    assert!(raw.dialog.is_some(), "{format:?} short F5");
    assert_eq!(raw.editor.navigation_order(), order);
    key(&mut raw, KeyCode::Esc);
    assert!(raw.dialog.is_none());
    assert_eq!(raw.editor.cursor().get(), 3);
    key(&mut raw, KeyCode::Right);
    assert_eq!(raw.editor.cursor().get(), 4);
    assert_unchanged(&mut raw, prefix);
}

#[test]
fn h21_dos_signatures_and_ne_target_systems() {
    for signature in [b"MZ", b"ZM"] {
        let mut image = dos::mz();
        image[..2].copy_from_slice(signature);
        check_round_trip(
            &image,
            BinaryFormat::Mz,
            "format.mz",
            KeyCode::Char('h'),
            AnalysisPage::Fields,
            dos::ENTRY,
        );
    }
    for os2 in [false, true] {
        let image = ne::with_resources(os2);
        check_round_trip(
            &image,
            BinaryFormat::Ne,
            "format.ne",
            KeyCode::F(6),
            AnalysisPage::NeSegments,
            ne::ENTRY,
        );
    }
}

#[test]
fn h21_linear_and_terse_headers() {
    for (lx, format, cap) in [
        (false, BinaryFormat::Le, "format.le"),
        (true, BinaryFormat::Lx, "format.lx"),
    ] {
        check_round_trip(
            &linear::with_tables(lx),
            format,
            cap,
            KeyCode::F(6),
            AnalysisPage::LinearObjects,
            linear::ENTRY,
        );
    }
    for (image, format) in [
        (te::te32(), BinaryFormat::Te32),
        (te::te64(), BinaryFormat::Te64),
    ] {
        check_round_trip(
            &image,
            format,
            "format.te",
            KeyCode::F(6),
            AnalysisPage::Regions,
            te::ENTRY,
        );
    }
}

#[test]
fn h21_netware_entry_exit_autoload_and_shared_payloads() {
    for (kind, format, cap) in [
        (0, BinaryFormat::Nlm, "format.netware.nlm"),
        (1, BinaryFormat::Lan, "format.netware.lan"),
        (2, BinaryFormat::Dsk, "format.netware.dsk"),
    ] {
        let image = netware::with_loader(kind);
        check_round_trip(
            &image,
            format,
            cap,
            KeyCode::F(7),
            AnalysisPage::NetwareLibraries,
            netware::ENTRY,
        );
        let mut app = ui(&image);
        key(&mut app, KeyCode::F(8));
        key(&mut app, KeyCode::F(7));
        let list = screen(&mut app, 80, 25);
        assert!(list.contains("TESTLIB") && list.contains("DEMO"));
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), Some(AnalysisPage::Overview));
        key(&mut app, KeyCode::F(6));
        assert_eq!(app.editor.cursor().get(), netware::EXIT as u64);
        key(&mut app, KeyCode::Backspace);
        assert_eq!(app.editor.cursor().get(), 0);
        assert_unchanged(&mut app, &image);

        for embedded in [false, true] {
            let (image, base) = netware::with_shared(kind, embedded);
            let mut app = ui(&image);
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::Char('t'));
            key(&mut app, KeyCode::End);
            assert!(screen(&mut app, 100, 35).contains("Shared exit"));
            key(&mut app, KeyCode::Enter);
            assert_eq!(app.editor.cursor().get(), (base + netware::EXIT) as u64);
            key(&mut app, KeyCode::F(8));
            key(&mut app, KeyCode::F(5));
            assert_eq!(app.editor.cursor().get(), (0x100 + netware::ENTRY) as u64);
            key(&mut app, KeyCode::Backspace);
            assert_eq!(app.editor.cursor().get(), (base + netware::EXIT) as u64);
            key(&mut app, KeyCode::Backspace);
            assert_eq!(app.editor.cursor().get(), 0);
            assert_unchanged(&mut app, &image);
        }
    }
}

fn check_header_jumps(image: &[u8], jumps: &[(u8, bool, usize)]) {
    for mode in [ViewMode::Hex, ViewMode::Code] {
        let mut app = ui(image);
        app.dispatch(Command::SetMode(mode));
        app.dispatch(Command::Goto(FileOffset::new(0x10)));
        for &(slot, ctrl, target) in jumps {
            screen(&mut app, 80, 25);
            key(&mut app, KeyCode::F(8));
            if ctrl {
                control(&mut app, KeyCode::F(slot));
            } else {
                key(&mut app, KeyCode::F(slot));
            }
            assert!(app.dialog.is_none());
            assert_eq!(app.editor.cursor().get(), target as u64);
        }
        for origin in jumps.iter().rev().skip(1).map(|jump| jump.2).chain([0x10]) {
            key(&mut app, KeyCode::Backspace);
            assert_eq!(app.editor.cursor().get(), origin as u64, "{mode:?}");
            assert_eq!(app.editor.mode(), mode);
        }
        assert_unchanged(&mut app, image);
    }
}

#[test]
fn h21_ne_header_jumps_return_in_reverse_order() {
    for os2 in [false, true] {
        check_header_jumps(
            &ne::with_resources(os2),
            &[(4, false, ne::HEADER), (2, true, ne::SEGMENTS)],
        );
    }
}

#[test]
fn h21_netware_header_jumps_return_in_reverse_order() {
    for kind in 0..=2 {
        check_header_jumps(
            &netware::with_loader(kind),
            &[
                (4, false, netware::CODE + 0x18),
                (6, false, netware::EXIT),
                (2, true, netware::CUSTOM),
                (9, true, netware::CODE),
                (10, true, netware::DATA),
            ],
        );
    }
}
