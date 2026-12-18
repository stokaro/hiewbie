//! The pixels view of an extension (ADR 0015, pixels point 1) with the
//! tile-pixels example.

use super::*;
use crate::extension_run::RunError;
use hiewbie_plugin::Rejection;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

/// The PXT1 file of the tile-pixels README: three 1-bit tiles (a face, a
/// heart, an arrow) and four 2-bit tiles (stripes, a ball, bricks, a
/// checkerboard).
fn pxt1() -> Vec<u8> {
    let mut bytes = b"PXT1\x03\x04\x00\x00".to_vec();
    for tile in ["3C42A581A599423C", "0066FFFF7E3C1800", "183C7EFF18181800"] {
        bytes.extend(hex(tile));
    }
    for tile in [
        "33333333333333330F0F0F0F0F0F0F0F",
        "3C42B1A18183463C003C7E7E7E7C3800",
        "FF1010FFFF0101FFEFEFEF00FEFEFE00",
        "55AA55AA55AA55AA55AA55AA55AA55AA",
    ] {
        bytes.extend(hex(tile));
    }
    bytes
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn tile_pixels() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/tile-pixels/tile-pixels.hxe")
}

/// The editor in Hex with the example loaded.
fn with_tile_pixels(mut ui: Ui<MemorySource>) -> Ui<MemorySource> {
    key(&mut ui, KeyCode::F(11));
    key(&mut ui, KeyCode::F(2));
    ui.paste(tile_pixels().to_str().unwrap());
    key(&mut ui, KeyCode::Enter);
    let catalog = screen(&mut ui, 80, 25);
    assert!(catalog.contains("draws pixels"), "{catalog}");
    key(&mut ui, KeyCode::Esc);
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui
}

fn open(ui: &mut Ui<MemorySource>) {
    index_command(ui, "extension.tile-pixels.tiles");
    assert!(ui.run_pending_extension(), "{}", screen(ui, 80, 25));
}

fn draw(ui: &mut Ui<MemorySource>, width: u16, height: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui.render(frame)).unwrap();
    terminal.backend().buffer().clone()
}

/// The screen position of the first half block of the grid.
fn origin(buffer: &Buffer) -> (u16, u16) {
    let area = buffer.area;
    (0..area.height)
        .flat_map(|y| (0..area.width).map(move |x| (x, y)))
        .find(|&(x, y)| buffer[(x, y)].symbol() == "▀")
        .expect("a drawn grid")
}

fn cursor(ui: &Ui<MemorySource>) -> (u16, u16) {
    let view = ui
        .extension_resident
        .as_ref()
        .unwrap()
        .pixel_view()
        .unwrap();
    (view.cursor.x, view.cursor.y)
}

const DARKEST: Color = Color::Rgb(0x0f, 0x38, 0x0f);
const LIGHTEST: Color = Color::Rgb(0x9b, 0xbc, 0x0f);

#[test]
fn a_pixels_view_draws_tiles_and_reviews_pixel_edits() {
    let sample = pxt1();
    let mut ui = with_tile_pixels(ui(&sample));
    open(&mut ui);
    let resident = ui.extension_resident.as_ref().unwrap();
    assert!(resident.focused);
    let grid = &resident.pixel_view().unwrap().grid;
    assert_eq!((grid.width(), grid.height()), (32, 18));
    let wide = screen(&mut ui, 120, 25);
    for text in [
        "PXT1 tiles",
        "Cell 0,0 = 0  FO 00000008",
        "PXT1: 3 1-bit and 4 2-bit tiles",
        "Esc editor",
    ] {
        assert!(wide.contains(text), "{text}: {wide}");
    }

    // Each character shows two rows; the cursor stands out from its color.
    let buffer = draw(&mut ui, 120, 25);
    let (x, y) = origin(&buffer);
    assert_eq!(buffer[(x, y)].fg, Color::Rgb(255, 255, 255));
    assert_eq!(buffer[(x, y)].bg, DARKEST);
    assert_eq!(buffer[(x + 2, y)].fg, LIGHTEST);
    assert_eq!(buffer[(x + 2, y)].bg, DARKEST);
    assert_eq!(buffer[(x, y + 1)].bg, LIGHTEST);

    // The arrows move the cell cursor.
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Right);
    assert!(screen(&mut ui, 120, 25).contains("Cell 2,0 = 3  FO 00000008"));

    // A digit proposes the byte; Escape discards it and the grid returns.
    key(&mut ui, KeyCode::Char('0'));
    assert!(ui.run_pending_extension());
    let review = screen(&mut ui, 80, 25);
    for text in [
        "PXT1 tiles proposes changes",
        "1-bit tile 0, pixel 2,0: 1 to 0",
        "Enter applies once | F5 Allow | F8 Deny | Esc discards",
    ] {
        assert!(review.contains(text), "{text}: {review}");
    }
    // At 80 columns the review shows over the editor; a wider screen keeps
    // the grid beside it, with the pixel as it would be.
    let beside = screen(&mut ui, 120, 25);
    assert!(beside.contains("Cell 2,0 = 0"), "{beside}");
    assert!(beside.contains("PXT1 tiles proposes changes"), "{beside}");
    assert_unchanged(&mut ui, &sample);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.dialog.is_none());
    let discarded = screen(&mut ui, 120, 25);
    assert!(discarded.contains("Changes discarded"), "{discarded}");
    assert!(discarded.contains("Cell 2,0 = 3"), "{discarded}");
    assert_unchanged(&mut ui, &sample);

    // Enter applies it as one undo step, and the view redraws from the bytes.
    key(&mut ui, KeyCode::Char('0'));
    assert!(ui.run_pending_extension());
    key(&mut ui, KeyCode::Enter);
    assert!(ui.dialog.is_none());
    let mut expected = sample.clone();
    expected[8] = 0x1c;
    assert_eq!(bytes(&mut ui), expected);
    assert!(screen(&mut ui, 120, 25).contains("Staged 1 changed byte; F9 saves, Ctrl+Z undoes"));
    ui.fit_extension_view(Rect::new(0, 0, 120, 25));
    ui.schedule_resident_extension();
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 120, 25).contains("Cell 2,0 = 0"));

    // In a 2-bit tile one pixel is two bytes, one in each plane. F5 allows
    // the module's edits, so the next one applies at once.
    for _ in 0..10 {
        key(&mut ui, KeyCode::Down);
    }
    assert!(screen(&mut ui, 120, 25).contains("Cell 2,10 = 1  FO 00000020"));
    key(&mut ui, KeyCode::Char('2'));
    assert!(ui.run_pending_extension());
    let review = screen(&mut ui, 80, 25);
    assert!(
        review.contains("2 bytes in 2 ranges, 00000020-00000028"),
        "{review}"
    );
    key(&mut ui, KeyCode::F(5));
    (expected[0x20], expected[0x28]) = (0x13, 0x2f);
    assert_eq!(bytes(&mut ui), expected);
    assert!(screen(&mut ui, 120, 25).contains("edits allowed until unload"));
    key(&mut ui, KeyCode::Char('3'));
    assert!(ui.run_pending_extension());
    assert!(ui.dialog.is_none());
    expected[0x20] = 0x33;
    assert_eq!(bytes(&mut ui), expected);

    // Another key only says what the keys do.
    key(&mut ui, KeyCode::Char('7'));
    assert!(ui.run_pending_extension());
    assert!(screen(&mut ui, 120, 25).contains("Keys 0 to 3 set the selected pixel"));
    assert_eq!(bytes(&mut ui), expected);

    // Enter goes to the bytes of the tile and gives the keys to the editor.
    key(&mut ui, KeyCode::Enter);
    assert_eq!(ui.editor.cursor().get(), 0x20);
    assert!(!ui.extension_resident.as_ref().unwrap().focused);

    // Each applied proposal is one undo step.
    for _ in 0..3 {
        ui.dispatch(Command::Undo);
    }
    assert_eq!(bytes(&mut ui), sample);
}

#[test]
fn a_click_selects_a_cell_and_a_narrow_screen_shows_the_view_alone() {
    use ratatui::crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind};

    let mut ui = with_tile_pixels(ui(&pxt1()));
    open(&mut ui);
    let buffer = draw(&mut ui, 120, 25);
    let (x, y) = origin(&buffer);
    let now = Instant::now();
    let click = |column, row, kind| MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    };
    for kind in [MouseEventKind::Down(Left), MouseEventKind::Up(Left)] {
        ui.mouse_at(click(x + 5, y + 2, kind), now);
    }
    assert_eq!(cursor(&ui), (5, 4));
    // The wheel moves two rows, the height of a character.
    ui.mouse_at(click(x + 5, y + 2, MouseEventKind::ScrollDown), now);
    assert_eq!(cursor(&ui), (5, 6));
    // A double click goes to the bytes of the tile.
    for kind in [
        MouseEventKind::Down(Left),
        MouseEventKind::Up(Left),
        MouseEventKind::Down(Left),
        MouseEventKind::Up(Left),
    ] {
        ui.mouse_at(click(x + 9, y, kind), now);
    }
    assert_eq!(cursor(&ui), (9, 0));
    assert_eq!(ui.editor.cursor().get(), 0x10);

    // At 80 columns the focused view takes the screen and keeps the cursor
    // in sight.
    key(&mut ui, KeyCode::Tab);
    for _ in 0..25 {
        key(&mut ui, KeyCode::Down);
    }
    let narrow = screen(&mut ui, 80, 25);
    assert!(narrow.contains("Cell 9,17 = 0  FO 00000030"), "{narrow}");
    assert!(narrow.contains("Esc editor"), "{narrow}");
    key(&mut ui, KeyCode::Esc);
    assert!(!screen(&mut ui, 80, 25).contains("Esc editor"));
}

#[test]
fn a_pixels_view_opens_by_the_rules_of_address_maps() {
    let refused = "PXT1 tiles does not apply to this file; see analysis.set-pixel-view";
    let mut plain = with_tile_pixels(ui(b"plain bytes"));
    index_command(&mut plain, "extension.tile-pixels.tiles");
    assert!(!plain.run_pending_extension());
    assert!(plain.extension_resident.is_none());
    assert!(screen(&mut plain, 120, 25).contains(refused));
    key(&mut plain, KeyCode::Esc);
    // A named view opens for any file; the module says what it sees.
    plain.dispatch(Command::SetPixelView("tile-pixels.grid".parse().unwrap()));
    open(&mut plain);
    assert!(screen(&mut plain, 120, 25).contains("Not a PXT1 file"));

    // None keeps it closed for a PXT1 file too.
    let mut off = with_tile_pixels(ui(&pxt1()));
    off.dispatch(Command::SetPixelView(
        hiewbie_core::pixels::PixelChoice::Off,
    ));
    index_command(&mut off, "extension.tile-pixels.tiles");
    assert!(!off.run_pending_extension());
    assert!(screen(&mut off, 120, 25).contains("Pixel views of extensions are off"));
}

#[test]
fn a_failed_pixels_view_changes_no_byte_and_stops_for_the_document() {
    let sample = pxt1();
    let mut ui = with_tile_pixels(ui(&sample));
    open(&mut ui);
    key(&mut ui, KeyCode::Char('1'));
    let run = ui.take_extension_run().unwrap();
    ui.finish_extension_run(run, Some(Err(RunError::Plugin(Rejection::Trap))), None);
    assert!(ui.dialog.is_none());
    let stopped = screen(&mut ui, 120, 25);
    assert!(stopped.contains("Extension: module trapped"), "{stopped}");
    assert_unchanged(&mut ui, &sample);
    key(&mut ui, KeyCode::Char('1'));
    assert!(!ui.run_pending_extension());
    assert_unchanged(&mut ui, &sample);

    // The view does not open again for this document.
    key(&mut ui, KeyCode::Esc);
    key(&mut ui, KeyCode::Esc);
    assert!(ui.extension_resident.is_none());
    index_command(&mut ui, "extension.tile-pixels.tiles");
    assert!(!ui.run_pending_extension());
    let refused = screen(&mut ui, 120, 25);
    assert!(
        refused.contains("tile-pixels.grid stopped for this document: module trapped"),
        "{refused}"
    );

    // A read-only document discards a proposal before the review.
    let document = Document::new(MemorySource::new(sample.clone()));
    let mut read_only =
        with_tile_pixels(Ui::new(Editor::new(document, true), "fixture.bin".into()));
    open(&mut read_only);
    key(&mut read_only, KeyCode::Char('1'));
    assert!(read_only.run_pending_extension());
    assert!(read_only.dialog.is_none());
    let discarded = screen(&mut read_only, 120, 25);
    assert!(
        discarded.contains("Proposed changes discarded: the document is open read-only"),
        "{discarded}"
    );
    assert_unchanged(&mut read_only, &sample);
}
