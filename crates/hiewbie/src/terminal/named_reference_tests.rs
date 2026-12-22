//! Named data references and interruption of a mapped search (#656).
use super::*;
use hiewbie_core::ReferenceKind;

const FIRST: usize = 0x210;
const SECOND: usize = 0x1_0320;
const OTHER: usize = 0x260;
const DATA: usize = 0x2_0200;
const TARGET: usize = DATA + 0x10;
const NEIGHBOR: usize = DATA + 0x20;

fn mapped_data_references() -> Vec<u8> {
    // PE32+ with two contiguous spans in both file and virtual space. The
    // second reference is more than one native search step past the first.
    let mut image = pe_fixture();
    image.resize(DATA + 0x200, 0);
    image[0x86..0x88].copy_from_slice(&2_u16.to_le_bytes());
    image[0xd0..0xd4].copy_from_slice(&0x2_2000_u32.to_le_bytes());
    let text = 0x188;
    let data = text + 40;
    for field in [8, 16] {
        image[text + field..text + field + 4].copy_from_slice(&0x2_0000_u32.to_le_bytes());
        image[data + field..data + field + 4].copy_from_slice(&0x200_u32.to_le_bytes());
    }
    image[data..data + 5].copy_from_slice(b".data");
    image[data + 12..data + 16].copy_from_slice(&0x2_1000_u32.to_le_bytes());
    image[data + 20..data + 24].copy_from_slice(&(DATA as u32).to_le_bytes());
    image[data + 36..data + 40].copy_from_slice(&0x4000_0040_u32.to_le_bytes());
    image[0x200..DATA].fill(0xcc);
    for (source, target) in [(FIRST, TARGET), (OTHER, NEIGHBOR), (SECOND, TARGET)] {
        // MOV RAX, [RIP + disp32].
        image[source..source + 3].copy_from_slice(&[0x48, 0x8b, 0x05]);
        let displacement = i32::try_from(target - (source + 7)).unwrap();
        image[source + 3..source + 7].copy_from_slice(&displacement.to_le_bytes());
    }
    image[TARGET] = 0x51;
    image[NEIGHBOR] = 0x72;
    image
}

fn select_data(app: &mut Ui<MemorySource>, offset: usize) {
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(offset as u64)));
    assert!(screen(app, 80, 25).contains("6DatRef"));
}

fn set_name(app: &mut Ui<MemorySource>, offset: usize, name: &str) {
    select_data(app, offset);
    app.key(KeyEvent::new(KeyCode::F(12), KeyModifiers::SHIFT));
    assert!(app.has_input_caret());
    control(app, KeyCode::Char('u'));
    type_text(app, name);
    key(app, KeyCode::Enter);
    assert!(app.dialog.is_none());
    let label = app
        .editor
        .annotations()
        .entries()
        .iter()
        .find(|entry| entry.anchor.offset == Some(offset as u64))
        .and_then(|entry| entry.value.text());
    assert_eq!(label, (!name.is_empty()).then_some(name));
}

fn finish_scan(app: &mut Ui<MemorySource>) {
    for _ in 0..8 {
        if !app.editor.is_searching() {
            return;
        }
        app.advance_search();
    }
    assert!(
        !app.editor.is_searching(),
        "bounded fixture scan did not finish"
    );
}

fn expect_exhausted(app: &mut Ui<MemorySource>, last_source: usize) {
    control(app, KeyCode::F(6));
    finish_scan(app);
    assert!(screen(app, 80, 25).contains("Target not found"));
    assert_eq!(app.editor.cursor().get(), last_source as u64);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    key(app, KeyCode::Esc);
}

fn finish_hit(app: &mut Ui<MemorySource>, source: usize, destination: u64) {
    assert!(app.editor.is_searching_references());
    finish_scan(app);
    assert!(app.dialog.is_none(), "{}", app.message);
    let hit = app.editor.reference_hit().unwrap();
    assert_eq!(hit.source.offset.get(), source as u64);
    assert_eq!(hit.source.len, 7);
    assert_eq!(hit.destination.get(), destination);
    assert_eq!(hit.kind, ReferenceKind::PcRelative);
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert_eq!(app.editor.cursor(), hit.source.offset);
}

#[test]
fn datref_follows_the_mapped_address_before_naming_after_rename_and_after_removal() {
    let image = mapped_data_references();
    let mut app = ui(&image);
    for name in [None, Some("count"), Some("total"), Some("")] {
        if let Some(name) = name {
            set_name(&mut app, TARGET, name);
            if name == "count" {
                set_name(&mut app, NEIGHBOR, name);
                assert_eq!(app.editor.annotations().entries().len(), 2);
            }
        }
        select_data(&mut app, TARGET);
        key(&mut app, KeyCode::F(6));
        finish_hit(&mut app, FIRST, 0x1_4002_1010);
        control(&mut app, KeyCode::F(6));
        finish_hit(&mut app, SECOND, 0x1_4002_1010);
        expect_exhausted(&mut app, SECOND);
        // Older visits remain in the cycle. Check the two newest hits.
        for at in [SECOND, FIRST] {
            key(&mut app, KeyCode::Char('0'));
            assert_eq!(
                app.editor.cursor().get(),
                at as u64,
                "return with name {name:?}"
            );
        }
        assert_unchanged(&mut app, &image);
    }
}

#[test]
fn datref_escape_keeps_the_last_hit_and_a_new_target_replaces_continuation() {
    let image = mapped_data_references();
    let mut app = ui(&image);
    set_name(&mut app, TARGET, "count");
    key(&mut app, KeyCode::F(6));
    finish_hit(&mut app, FIRST, 0x1_4002_1010);
    let before = screen(&mut app, 80, 25);
    let old_top = app.top;
    let history = app.editor.navigation_order();
    let first = app.editor.reference_hit();
    control(&mut app, KeyCode::F(6));
    app.advance_search();
    assert!(app.editor.is_searching_references());
    let progress = app.scan_position.unwrap().get();
    assert!(progress > FIRST as u64 && progress < SECOND as u64);
    key(&mut app, KeyCode::Esc);
    assert!(!app.editor.is_searching());
    assert_eq!(app.editor.mode(), ViewMode::Code);
    assert_eq!(app.editor.cursor().get(), FIRST as u64);
    assert_eq!(app.editor.navigation_order(), history);
    assert_eq!(app.editor.reference_hit(), first);
    assert!(screen(&mut app, 80, 25).contains("Aborted by hacker"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.top, old_top);
    assert_eq!(
        screen(&mut app, 80, 25).lines().nth(1),
        before.lines().nth(1)
    );
    control(&mut app, KeyCode::F(6));
    finish_hit(&mut app, SECOND, 0x1_4002_1010);
    select_data(&mut app, NEIGHBOR);
    key(&mut app, KeyCode::F(6));
    finish_hit(&mut app, OTHER, 0x1_4002_1020);
    expect_exhausted(&mut app, OTHER);
    assert_unchanged(&mut app, &image);

    select_data(&mut app, TARGET);
    key(&mut app, KeyCode::F(3));
    type_text(&mut app, "A5B");
    let mut staged = image.clone();
    staged[TARGET] = 0xa5;
    assert_eq!(bytes(&mut app), staged);
    assert_eq!(app.pending_nibble, Some(11));
    key(&mut app, KeyCode::F(6));
    assert!(!app.editor.is_searching());
    assert!(app.editor.is_editing());
    assert_eq!(app.pending_nibble, Some(11));
    assert_eq!(bytes(&mut app), staged);
    app.dispatch(Command::DiscardEdit);
    assert_unchanged(&mut app, &image);
}
