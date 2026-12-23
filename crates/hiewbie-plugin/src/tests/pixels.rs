//! The pixels point: load checks, grid records, the budget of a call and
//! the proposal in the reply to a key.

use hiewbie_core::extensions::Edited;
use hiewbie_core::pixels::PixelGrid;

use super::*;

/// Two 2-by-2 tiles; the bytes of the first are 4 and 5.
const GRID: &str = "Q 0 000000\nQ 1 FFffff\nY 0 0110\nY 1 1001\nZ 0 0 2 2 4 2\n";
/// The reply to a key: the grid after the change and the change.
const KEY_REPLY: &str = "Q 0 000000\nQ 1 ffffff\nY 0 1110\nY 1 1001\nE 4 80\nM Pixel set\n";
const KEY_AT: i32 = 512;
/// Where the calls leave the address of their reply for `hiewbie_output`.
const REPLY_AT: i32 = 1024;

fn store(at: i32, value: i32) -> Vec<u8> {
    let mut body = i32_const(at);
    body.extend(i32_const(value));
    body.extend([0x36, 2, 0]);
    body
}

fn manifest(edits: bool) -> AnalysisManifest {
    let text = format!(
        "hiewbie-extension 4\nkind=plugin\nid=tiles\nname=Tiles\nversion=1.0.0\n\
         input=document\nformat=0:50585431\ncontributes=pixels@1\n\
         command=show:-:Tiles:Show the tiles\nplacement=show:index\n\
         applies=show:document\nview=tiles:show:CHR tiles:pixels\n\
         subscribe=tiles:revision\n{}",
        if edits { "capability=edit\n" } else { "" }
    );
    let Descriptor::Analysis(manifest) = Descriptor::parse(&text).unwrap() else {
        panic!("expected the pixels manifest");
    };
    *manifest
}

/// A pixels view: the analysis and each update draw [`GRID`]; an update
/// with a key replies [`KEY_REPLY`].
fn drawing() -> Guest {
    let mut data = GRID.as_bytes().to_vec();
    data.resize(KEY_AT as usize, b' ');
    data.extend(KEY_REPLY.as_bytes());
    let mut update = vec![0x20, 0];
    update.extend(i32_const(abi2::EVENT_ACTION as i32));
    update.extend([0x71, 0x04, 0x7f]);
    update.extend(store(REPLY_AT, KEY_AT));
    update.extend(i32_const(KEY_REPLY.len() as i32));
    update.push(0x05);
    update.extend(store(REPLY_AT, 0));
    update.extend(i32_const(GRID.len() as i32));
    update.push(0x0b);
    let mut output = i32_const(REPLY_AT);
    output.extend([0x28, 2, 0]);
    Guest {
        abi: INTEGRATED_ABI,
        data,
        update: Some(update),
        output_body: Some(output),
        imports: READS.to_vec(),
        ..Guest::returning(GRID.len() as i32)
    }
}

const DOCUMENT: DocumentInfo = DocumentInfo { len: 32, cursor: 0 };

fn open(plugin: &Plugin) -> Analysis {
    let mut analysis = plugin
        .start_document(DOCUMENT)
        .unwrap()
        .with_invocation("extension-view.tiles.tiles".into());
    assert!(analysis.with_pixels());
    analysis
}

fn run(analysis: &mut Analysis) -> Result<Report, Rejection> {
    analysis.run(&AtomicBool::new(false), &mut no_document)
}

fn grid(report: &Report) -> &PixelGrid {
    report.pixels.as_ref().expect("a grid")
}

#[test]
fn a_pixels_view_draws_a_grid_and_names_the_bytes_of_its_cells() {
    let plugin = Plugin::load_validated(&drawing().encode(), &manifest(false)).unwrap();
    assert!(plugin.draws_pixels());
    assert!(!plugin.edits_cells());
    let mut analysis = open(&plugin);
    assert!(analysis.draws_pixels());
    let report = run(&mut analysis).unwrap();
    // A pixels view starts only on a fresh analysis.
    assert!(!analysis.with_pixels());
    let cells = grid(&report);
    assert_eq!((cells.width(), cells.height()), (4, 2));
    assert_eq!(cells.cell_color(1, 0), Some([0xff; 3]));
    assert_eq!(
        cells.range_at(1, 1).map(|range| range.offset.get()),
        Some(4)
    );
    assert_eq!(cells.range_at(2, 0), None);
    assert!(report.view.is_empty());
    assert_eq!(report.edited, None);
    // A revision redraws the grid.
    assert!(analysis.update(abi2::EVENT_REVISION));
    assert_eq!(grid(&run(&mut analysis).unwrap()), cells);
    // Without capability=edit a key cannot propose bytes.
    assert!(analysis.update(abi2::EVENT_ACTION));
    assert_eq!(
        run(&mut analysis).err(),
        Some(Rejection::Output(
            "a pixels view proposes bytes only with capability=edit in the manifest"
        ))
    );
    // Without the call, the same module reports as any other view.
    assert!(!plugin.start_document(DOCUMENT).unwrap().draws_pixels());
}

#[test]
fn the_reply_to_a_key_proposes_bytes_and_shows_the_result() {
    let plugin = Plugin::load_validated(&drawing().encode(), &manifest(true)).unwrap();
    assert!(plugin.edits_cells());
    let mut analysis = open(&plugin);
    let before = run(&mut analysis).unwrap();
    assert_eq!(before.edited, None);
    assert!(analysis.update(abi2::EVENT_ACTION | abi2::EVENT_REVISION));
    let report = run(&mut analysis).unwrap();
    assert_eq!(report.message.as_deref(), Some("Pixel set"));
    assert_eq!(
        report.edited,
        Some(Edited::Fields(vec![(FileOffset::new(4), vec![0x80])]))
    );
    assert_eq!(grid(&report).index(0, 0), Some(1));
    // Only the reply to a key proposes.
    assert!(analysis.update(abi2::EVENT_REVISION));
    let report = run(&mut analysis).unwrap();
    assert_eq!(report.edited, None);
    assert_eq!(grid(&report), grid(&before));
}

#[test]
fn a_module_without_the_point_does_not_draw_pixels() {
    let text = String::from(
        "hiewbie-extension 4\nkind=plugin\nid=tiles\nname=Tiles\nversion=1.0.0\n\
         input=document\ncommand=show:-:Tiles:Show the tiles\nplacement=show:index\n\
         applies=show:document\nview=tiles:show:Tiles:list\nsubscribe=tiles:revision\n",
    );
    let Descriptor::Analysis(list) = Descriptor::parse(&text).unwrap() else {
        panic!("expected a manifest");
    };
    let plugin = Plugin::load_validated(&drawing().encode(), &list).unwrap();
    assert!(!plugin.draws_pixels());
    let mut analysis = plugin.start_document(DOCUMENT).unwrap();
    assert!(!analysis.with_pixels());
    // The host starts a pixels view by its invocation, and only that view.
    let mut editor = editor(vec![0; 32]);
    let manifest = manifest(true);
    let plugin = Plugin::load_validated(&drawing().encode(), &manifest).unwrap();
    for (invocation, pixels) in [
        ("extension-view.tiles.tiles", true),
        ("extension.tiles.show", false),
    ] {
        let given = Given {
            invocation: invocation.into(),
            ..Given::default()
        };
        let analysis = start(&plugin, &manifest, &mut editor, given)
            .unwrap()
            .analysis;
        assert_eq!(analysis.draws_pixels(), pixels, "{invocation}");
    }
}

#[test]
fn every_record_of_a_grid_is_checked() {
    let parse = |reply: &str| {
        crate::pixels::parse_pixel_reply(reply.as_bytes(), 32, crate::pixels::Proposals::Allowed)
    };
    let refused = |reply: &str| parse(reply).err();
    let output = |reason| Some(Rejection::Output(reason));
    let rows = "Q 0 000000\nY 0 00\n";
    let mut wide = String::from("Q 0 000000\nY 0 ");
    wide.push_str(&"0".repeat(257));
    let mut tall = String::from("Q 0 000000\n");
    for row in 0..=256 {
        tall.push_str(&format!("Y {row} 0\n"));
    }
    let mut many = String::from(rows);
    for at in 0..17 {
        many.push_str(&format!("E {at} 00\n"));
    }
    let mut rectangles = String::from("Q 0 000000\n");
    for row in 0..65 {
        rectangles.push_str(&format!("Y {row} {}\n", "0".repeat(64)));
    }
    for at in 0..=4096 {
        rectangles.push_str(&format!("Z {} {} 1 1 0 1\n", at % 64, at / 64));
    }
    for (reply, reason) in [
        ("Q 0 00000\n", "a palette color has six hexadecimal digits"),
        ("Q 0 00000g\n", "a palette color has six hexadecimal digits"),
        ("Q 10 000000\n", "a palette index is one hexadecimal digit"),
        ("Q g 000000\n", "a palette index is one hexadecimal digit"),
        ("Q 0\n", "expected Q <index> <rrggbb>"),
        (
            "Q 0 000000\nQ 0 ffffff\n",
            "a palette entry is declared twice",
        ),
        (
            "Y 0 0\n",
            "a cell names a palette entry that no Q record declares",
        ),
        (
            "Q 0 000000\nY 1 0\n",
            "the rows of a grid come in order from 0",
        ),
        ("Q 0 000000\nY 00 0\n", "expected Y <row> <cells>"),
        ("Q 0 000000\nY 0 0g\n", "a cell is one hexadecimal digit"),
        ("Q 0 000000\nY 0 \n", "a row has 1 to 256 cells"),
        (&wide, "a row has 1 to 256 cells"),
        (&tall, "a grid has at most 256 rows"),
        (
            "Q 0 000000\nY 0 00\nY 1 0\n",
            "the rows of a grid have the same number of cells",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 0 0 1 1 32 1\n",
            "the bytes of a rectangle lie outside the document",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 0 0 1 1 0 0\n",
            "the bytes of a rectangle lie outside the document",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 0 0 0 1 0 1\n",
            "a rectangle has at least one cell",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 1 0 2 1 0 1\n",
            "a rectangle lies outside the grid",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 300 0 1 1 0 1\n",
            "a rectangle lies outside the grid",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 0 0 1 1 0\n",
            "expected Z <x> <y> <width> <height> <offset> <length>",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 0 0 1 1 0 1 9\n",
            "expected Z <x> <y> <width> <height> <offset> <length>",
        ),
        (
            "Q 0 000000\nY 0 00\nZ 0 0 2 1 0 1\nZ 1 0 1 1 1 1\n",
            "two rectangles share a cell",
        ),
        (&rectangles, "a grid has at most 4096 rectangles with bytes"),
        ("E 32 00\n", "a proposed range lies outside the document"),
        (
            "E 0 0\n",
            "a proposed range has 1 to 256 bytes in hexadecimal pairs",
        ),
        (
            "E 4 00\nE 4 00\n",
            "proposed ranges must be in order and not overlap",
        ),
        (&many, "a reply proposes at most 16 ranges"),
        ("M one\nM two\n", "more than one message"),
        ("V row\n", "a pixels view has only Q, Y, Z, E and M records"),
        (
            "F 0 1 finding\n",
            "a pixels view has only Q, Y, Z, E and M records",
        ),
        ("Yé\n", "a pixels view has only Q, Y, Z, E and M records"),
    ] {
        assert_eq!(refused(reply), output(reason), "{reply:?}");
    }
    assert_eq!(
        crate::pixels::parse_pixel_reply(&[0xff], 32, crate::pixels::Proposals::Allowed).err(),
        output("the reply is not UTF-8")
    );
    assert_eq!(
        crate::pixels::parse_pixel_reply(b"E 0 00\n", 32, crate::pixels::Proposals::NotAKey).err(),
        output("a pixels view proposes bytes only in the reply to a key")
    );
    // An empty reply draws nothing; the largest grid fits.
    assert!(grid(&parse("\n").unwrap()).is_empty());
    let mut largest = String::from("Q f 123456\n");
    for row in 0..256 {
        largest.push_str(&format!("Y {row} {}\n", "F".repeat(256)));
    }
    largest.push_str("Z 0 0 256 256 0 32\n");
    let report = parse(&largest).unwrap();
    assert_eq!(grid(&report).cell_color(255, 255), Some([0x12, 0x34, 0x56]));
    assert_eq!(
        grid(&report).range_at(255, 255).map(|range| range.len),
        Some(32)
    );
}

#[test]
fn a_pixels_view_has_the_budget_of_a_page() {
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    let guest = Guest {
        update: Some(spin),
        ..drawing()
    };
    let plugin = Plugin::load_validated(&guest.encode(), &manifest(true)).unwrap();
    let mut analysis = open(&plugin);
    run(&mut analysis).unwrap();
    assert!(analysis.update(abi2::EVENT_ACTION));
    let stopped = run(&mut analysis).err();
    assert!(
        matches!(
            stopped,
            Some(Rejection::Fuel | Rejection::Deadline(MAX_SCREEN_TIME))
        ),
        "{stopped:?}"
    );
    // A failed call takes no more updates.
    assert!(!analysis.update(abi2::EVENT_REVISION));
    // An oversized reply is refused before it is read.
    let oversized = Guest {
        analyze: i32_const(MAX_OUTPUT_BYTES as i32 + 1),
        ..drawing()
    };
    let plugin = Plugin::load_validated(&oversized.encode(), &manifest(false)).unwrap();
    assert_eq!(
        run(&mut open(&plugin)).err(),
        Some(Rejection::Output(REPORT_LENGTH))
    );
    // A trap fails the call.
    let trapping = Guest {
        update: Some(vec![0x00]),
        ..drawing()
    };
    let plugin = Plugin::load_validated(&trapping.encode(), &manifest(false)).unwrap();
    let mut analysis = open(&plugin);
    run(&mut analysis).unwrap();
    assert!(analysis.update(abi2::EVENT_REVISION));
    assert_eq!(run(&mut analysis).err(), Some(Rejection::Trap));
}
