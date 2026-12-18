use super::*;

fn range(x: u16, y: u16, width: u16, height: u16, offset: u64, len: u64) -> CellRange {
    CellRange {
        x,
        y,
        width,
        height,
        offset: FileOffset::new(offset),
        len,
    }
}

/// Two 2-by-2 tiles side by side with two colors.
fn tiles() -> PixelGrid {
    let mut grid = GridBuilder::default();
    grid.color(1, [0xff, 0xff, 0xff]).unwrap();
    grid.color(0, [0, 0, 0]).unwrap();
    grid.row(0, &[0, 1, 1, 0]).unwrap();
    grid.row(1, &[1, 0, 0, 1]).unwrap();
    grid.range(range(0, 0, 2, 2, 16, 2), 32).unwrap();
    grid.range(range(2, 0, 2, 2, 18, 2), 32).unwrap();
    grid.finish().unwrap()
}

#[test]
fn a_grid_names_colors_and_bytes_by_cell() {
    let grid = tiles();
    assert_eq!((grid.width(), grid.height()), (4, 2));
    assert!(!grid.is_empty());
    assert_eq!(grid.index(1, 0), Some(1));
    assert_eq!(grid.index(4, 0), None);
    assert_eq!(grid.index(0, 2), None);
    assert_eq!(grid.cell_color(0, 1), Some([0xff, 0xff, 0xff]));
    assert_eq!(grid.row(1), [1, 0, 0, 1]);
    assert!(grid.row(2).is_empty());
    assert_eq!(
        grid.palette().collect::<Vec<_>>(),
        [(0, [0, 0, 0]), (1, [0xff, 0xff, 0xff])]
    );
    assert_eq!(
        grid.range_at(3, 1).map(|range| range.offset.get()),
        Some(18)
    );
    assert_eq!(grid.range_at(1, 1).map(|range| range.len), Some(2));
    assert_eq!(grid.ranges().len(), 2);
}

#[test]
fn an_empty_grid_has_no_cells() {
    let grid = GridBuilder::default().finish().unwrap();
    assert!(grid.is_empty());
    assert_eq!(grid.index(0, 0), None);
    assert_eq!(CellCursor { x: 5, y: 5 }.fit(&grid), CellCursor::default());
    let mut outside = GridBuilder::default();
    outside.range(range(0, 0, 1, 1, 0, 1), 1).unwrap();
    assert_eq!(outside.finish(), Err("a rectangle lies outside the grid"));
}

#[test]
fn the_records_of_a_grid_keep_their_limits() {
    let mut grid = GridBuilder::default();
    assert_eq!(
        grid.color(16, [0; 3]),
        Err("a palette has the entries 0 to 15")
    );
    grid.color(15, [1, 2, 3]).unwrap();
    assert_eq!(
        grid.color(15, [1, 2, 3]),
        Err("a palette entry is declared twice")
    );
    assert_eq!(
        grid.row(1, &[15]),
        Err("the rows of a grid come in order from 0")
    );
    assert_eq!(grid.row(0, &[]), Err("a row has 1 to 256 cells"));
    assert_eq!(grid.row(0, &[15; 257]), Err("a row has 1 to 256 cells"));
    assert_eq!(grid.row(0, &[16]), Err("a cell is one hexadecimal digit"));
    grid.row(0, &[15; 256]).unwrap();
    assert_eq!(
        grid.row(1, &[15; 255]),
        Err("the rows of a grid have the same number of cells")
    );
    for row in 1..256 {
        grid.row(row, &[15; 256]).unwrap();
    }
    assert_eq!(
        grid.row(256, &[15; 256]),
        Err("a grid has at most 256 rows")
    );
    assert_eq!(
        grid.range(range(0, 0, 0, 1, 0, 1), 8),
        Err("a rectangle has at least one cell")
    );
    assert_eq!(
        grid.range(range(0, 0, 1, 1, 8, 1), 8),
        Err("the bytes of a rectangle lie outside the document")
    );
    assert_eq!(
        grid.range(range(0, 0, 1, 1, 0, 0), 8),
        Err("the bytes of a rectangle lie outside the document")
    );
    assert_eq!(
        grid.range(range(0, 0, 1, 1, u64::MAX, 2), u64::MAX),
        Err("the bytes of a rectangle lie outside the document")
    );
    for at in 0..MAX_CELL_RANGES {
        let (x, y) = ((at % 64) as u16, (at / 64) as u16);
        grid.range(range(x, y, 1, 1, 0, 1), 8).unwrap();
    }
    assert_eq!(
        grid.range(range(255, 255, 1, 1, 0, 1), 8),
        Err("a grid has at most 4096 rectangles with bytes")
    );
    let grid = grid.finish().unwrap();
    assert_eq!((grid.width(), grid.height()), (256, 256));
}

#[test]
fn a_finished_grid_has_known_colors_and_apart_rectangles() {
    let mut unknown = GridBuilder::default();
    unknown.color(0, [0; 3]).unwrap();
    unknown.row(0, &[0, 2]).unwrap();
    assert_eq!(
        unknown.finish(),
        Err("a cell names a palette entry that no Q record declares")
    );
    let mut overlapping = GridBuilder::default();
    overlapping.color(0, [0; 3]).unwrap();
    overlapping.row(0, &[0, 0, 0]).unwrap();
    overlapping.range(range(0, 0, 2, 1, 0, 1), 4).unwrap();
    overlapping.range(range(1, 0, 2, 1, 1, 1), 4).unwrap();
    assert_eq!(overlapping.finish(), Err("two rectangles share a cell"));
    let mut wide = GridBuilder::default();
    wide.color(0, [0; 3]).unwrap();
    wide.row(0, &[0, 0, 0]).unwrap();
    wide.range(range(2, 0, 2, 1, 0, 1), 4).unwrap();
    assert_eq!(wide.finish(), Err("a rectangle lies outside the grid"));
}

#[test]
fn the_cursor_stays_inside_the_grid() {
    let grid = tiles();
    let cursor = CellCursor::default();
    assert_eq!(cursor.step(-1, -1, &grid), CellCursor { x: 0, y: 0 });
    assert_eq!(cursor.step(3, 1, &grid), CellCursor { x: 3, y: 1 });
    assert_eq!(cursor.step(100, 100, &grid), CellCursor { x: 3, y: 1 });
    assert_eq!(
        CellCursor { x: 9, y: 9 }.fit(&grid),
        CellCursor { x: 3, y: 1 }
    );
}

#[test]
fn a_choice_reads_auto_none_or_a_view() {
    assert_eq!("auto".parse(), Ok(PixelChoice::Auto));
    assert_eq!("none".parse(), Ok(PixelChoice::Off));
    let view: PixelChoice = "tile-pixels.tiles".parse().unwrap();
    assert_eq!(view.to_string(), "tile-pixels.tiles");
    assert_eq!(PixelChoice::Off.to_string(), "none");
    assert_eq!(PixelChoice::default().to_string(), "auto");
    for wrong in ["tile-pixels", "a.b.c", "A.b", ""] {
        assert_eq!(wrong.parse::<PixelChoice>(), Err(ParsePixelChoiceError));
    }
}
