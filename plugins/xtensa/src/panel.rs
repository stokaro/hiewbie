//! The F8 screens (ADR 0015, format-view point 2): the header of the image and,
//! over it, the table of the segments or the table of the images.
//!
//! The editor calls the plugin once per key. Every call reads the headers again,
//! so a screen never shows bytes that have changed since.

use std::fmt::Write;

use crate::image::{Checksum, Chip, Image, Images, MAX_SEGMENTS, Place, Segment};
use crate::{Source, map};

const HEADER_COLUMNS: u16 = 74;
const SEGMENT_COLUMNS: u16 = 70;
const IMAGE_COLUMNS: u16 = 58;
/// The rows that the frame of a window and its margin take.
const FRAME: u16 = 4;
/// A table shows at most this many rows.
const TABLE_ROWS: u16 = 16;

/// What the user did, as the editor reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    /// The editor needs the windows again, or the key has no meaning here.
    Redraw,
    Enter,
    Escape,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Function(u8),
    Select(usize),
    Open(usize),
}

/// What the editor shows around the screen.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub rows: u16,
    /// Changes with every edit of the document.
    pub revision: u64,
    /// The bank that the user selected in the slot of the address map.
    pub selected: Option<u64>,
}

/// The table over the header, with its selected row.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Table {
    #[default]
    None,
    Segments(usize),
    Images(usize),
}

/// The checksum of an image: the revision of the file, the offset of the image
/// and the result.
type Known = (u64, u64, Checksum);

#[derive(Default)]
pub struct Panel {
    table: Table,
    /// The last checksum. It reads the whole image, so it is not made again for
    /// each key.
    checksum: Option<Known>,
}

impl Panel {
    /// F8: show the header.
    pub fn open(&mut self, source: &mut dyn Source, view: View) -> String {
        self.table = Table::None;
        self.press(source, view, Key::Redraw)
    }

    pub fn press(&mut self, source: &mut dyn Source, view: View, key: Key) -> String {
        self.answer(source, view, key)
            .unwrap_or_else(|error| format!("A header\nN {error}\n"))
    }

    fn answer(&mut self, source: &mut dyn Source, view: View, key: Key) -> Result<String, String> {
        let images = Images::read(source)?;
        let shown = images.shown(view.selected);
        let image = images.0.get(shown).ok_or("The file has no such image")?;
        let checksum = self.checksum(source, image, view.revision)?;
        let action = self.handle(&images, shown, image, view, key);
        let mut out = String::new();
        header(&mut out, &images, shown, image, checksum, view);
        match self.table {
            Table::None => {}
            Table::Segments(row) => segments(&mut out, image, row, view),
            Table::Images(row) => list(&mut out, &images, shown, row, view),
        }
        self.keys(&mut out, &images, image);
        out.push_str(&action);
        Ok(out)
    }

    fn checksum(
        &mut self,
        source: &mut dyn Source,
        image: &Image,
        revision: u64,
    ) -> Result<Checksum, String> {
        match self.checksum {
            Some((known, start, checksum)) if (known, start) == (revision, image.start) => {
                Ok(checksum)
            }
            _ => {
                let checksum = image.check(source)?;
                self.checksum = Some((revision, image.start, checksum));
                Ok(checksum)
            }
        }
    }

    /// Change the state. Returns the record of what the editor does, if any.
    fn handle(
        &mut self,
        images: &Images,
        shown: usize,
        image: &Image,
        view: View,
        key: Key,
    ) -> String {
        let (row, count) = match self.table {
            Table::None => {
                match key {
                    Key::Escape => return "A close\n".into(),
                    Key::Function(4) => return format!("A offset {} keep\n", image.start),
                    Key::Function(5) => return entry(image, "keep"),
                    Key::Function(6) if !image.segments.is_empty() => {
                        self.table = Table::Segments(0);
                    }
                    Key::Function(7) if images.0.len() > 1 => self.table = Table::Images(shown),
                    _ => {}
                }
                return String::new();
            }
            Table::Segments(row) => (row, image.segments.len()),
            Table::Images(row) => (row, images.0.len()),
        };
        let last = count.saturating_sub(1);
        let page = body(TABLE_ROWS.min(count as u16) + FRAME, view).max(1);
        let row = match key {
            Key::Escape | Key::Function(8) => {
                self.table = Table::None;
                return String::new();
            }
            Key::Up => row.saturating_sub(1),
            Key::Down => row + 1,
            Key::PageUp => row.saturating_sub(page),
            Key::PageDown => row + page,
            Key::Home => 0,
            Key::End => last,
            Key::Select(row) | Key::Open(row) => row,
            Key::Enter | Key::Redraw | Key::Function(_) => row,
        }
        .min(last);
        let take = matches!(key, Key::Enter | Key::Open(_));
        if let Table::Images(_) = self.table {
            self.table = Table::Images(row);
            if take {
                self.table = Table::None;
                return format!("A bank {} {row}\n", map::SLOT);
            }
            // The addresses on the screen can be those of another image, so both keys
            // lead to Hex.
            return match (key, images.0.get(row)) {
                (Key::Function(4), Some(image)) => format!("A offset {} hex\n", image.start),
                (Key::Function(5), Some(image)) => entry(image, "hex"),
                _ => String::new(),
            };
        }
        self.table = Table::Segments(row);
        match (key, image.segments.get(row)) {
            // As the object table of an executable, which leads to the bytes.
            (_, Some(segment)) if take && segment.present > 0 => {
                format!("A offset {} keep\n", segment.start)
            }
            (_, Some(_)) if take => "X The image has no bytes of this segment\n".into(),
            (Key::Function(4), Some(segment)) => format!("A offset {} hex\n", segment.header),
            (Key::Function(5), _) => entry(image, "keep"),
            _ => String::new(),
        }
    }

    fn keys(&self, out: &mut String, images: &Images, image: &Image) {
        let entry = if image.entry_offset().is_some() {
            "K 5 Entry|Go to the entry point in the current mode\n"
        } else {
            "U 5 Entry|No segment of the image has the entry point\n"
        };
        match self.table {
            Table::None => {
                out.push_str("K 4 GoHdr|Go to the image header in the current mode\n");
                out.push_str(entry);
                out.push_str(if image.segments.is_empty() {
                    "U 6 SegTbl|The image has no segment in the file\n"
                } else {
                    "K 6 SegTbl|List the segments with their addresses\n"
                });
                out.push_str(if images.0.len() > 1 {
                    "K 7 Image|Select one of the images of the file\n"
                } else {
                    "U 7 Image|The file has one image\n"
                });
            }
            Table::Segments(_) => {
                out.push_str("K 4 GoHdr|Go to the header of the segment in Hex\n");
                out.push_str(entry);
                out.push_str("K 8 Header|Return to the image header\n");
            }
            Table::Images(row) => {
                let selected = images.0.get(row).unwrap_or(image);
                out.push_str("K 4 GoHdr|Go to the header of the selected image in Hex\n");
                out.push_str(if selected.entry_offset().is_some() {
                    "K 5 Entry|Go to the entry point of the selected image in Hex\n"
                } else {
                    "U 5 Entry|No segment of the selected image has the entry point\n"
                });
                out.push_str("K 8 Header|Return to the image header\n");
            }
        }
    }
}

/// The record that goes to the entry point, if a segment of the file has it.
fn entry(image: &Image, mode: &str) -> String {
    image
        .entry_offset()
        .map_or_else(String::new, |offset| format!("A offset {offset} {mode}\n"))
}

/// The rows that a window of `rows` rows has for text. The key bar is never
/// covered, and a very low window has no margin.
fn body(rows: u16, view: View) -> usize {
    let height = usize::from(rows.min(view.rows.saturating_sub(1)));
    height.saturating_sub(if height >= 5 { 4 } else { 2 })
}

/// The rows of a table that are on the screen. The selected one stays near the
/// middle.
fn visible(count: usize, selected: usize, height: u16, view: View) -> std::ops::Range<usize> {
    let shown = body(height, view);
    let first = selected
        .saturating_sub(shown / 2)
        .min(count.saturating_sub(shown));
    first..(first + shown).min(count)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let space = if out.is_empty() { "" } else { " " };
        let _ = write!(out, "{space}{byte:02X}");
        out
    })
}

/// How the chip reads its flash memory.
fn mode(value: u8) -> &'static str {
    ["QIO", "QOUT", "DIO", "DOUT", "fast read", "slow read"]
        .get(usize::from(value))
        .copied()
        .unwrap_or("unknown mode")
}

/// The size and the clock of the flash memory in the byte 3. Two sizes of the
/// ESP8266 have the names of esptool: a program can have 1 MB in these layouts, and
/// 512 KB with the plain `2 MB` and `4 MB`.
fn flash(chip: Chip, value: u8) -> String {
    const SIZES: [&str; 8] = [
        "1 MB", "2 MB", "4 MB", "8 MB", "16 MB", "32 MB", "64 MB", "128 MB",
    ];
    const ESP8266: [&str; 10] = [
        "512 KB", "256 KB", "1 MB", "2 MB", "4 MB", "2MB-c1", "4MB-c1", "", "8 MB", "16 MB",
    ];
    let (size, clock) = (usize::from(value >> 4), value & 15);
    let sizes = if chip == Chip::Esp8266 {
        &ESP8266[..]
    } else {
        &SIZES
    };
    let size = sizes.get(size).filter(|size| !size.is_empty());
    let size = size.copied().unwrap_or("unknown size");
    // Some of the other chips read the clock in another way.
    if chip.profile().is_none() {
        return size.into();
    }
    let clock = match clock {
        0 => "40 MHz",
        1 => "26 MHz",
        2 => "20 MHz",
        15 => "80 MHz",
        _ => "unknown clock",
    };
    format!("{size}, {clock}")
}

/// The rows of the chip revisions that can run the image. The header has a number
/// like 301 for 3.1.
fn revisions(image: &Image) -> [(usize, usize, &'static str, String); 2] {
    let number = |at| u16::from_le_bytes([image.byte(at), image.byte(at + 1)]);
    let text = |value: u16| format!("{}.{}", value / 100, value % 100);
    let (oldest, newest) = (number(15), number(17));
    // Older tools write 0 in both fields and know only the byte in front of them. It
    // has the minor number of the ESP32-C3 and the major one of the other chips.
    let older = image.byte(14);
    let first = if oldest == 0 && older > 0 && matches!(newest, 0 | u16::MAX) {
        let text = if image.chip == Chip::Id(5) {
            format!("0.{older}")
        } else {
            format!("{older}.0")
        };
        (14, 1, "Oldest revision", text)
    } else {
        (15, 2, "Oldest revision", text(oldest))
    };
    // The boot loader takes both values for a field that is not set.
    let last = if matches!(newest, 0 | u16::MAX) {
        "any".into()
    } else {
        text(newest)
    };
    [first, (17, 2, "Newest revision", last)]
}

fn header(
    out: &mut String,
    images: &Images,
    shown: usize,
    image: &Image,
    checksum: Checksum,
    view: View,
) {
    let field = |mark: char, at: usize, length: usize, name: &str, value: &str| {
        let bytes = hex(image.field(at, length));
        let (mark, value) = if bytes.is_empty() {
            ('!', "the image ends before it")
        } else {
            (mark, value)
        };
        let place = image.start + at as u64;
        format!("{mark}{place:08X}  {name:<16} {bytes:<12} {value}")
    };
    let count = image.segment_count();
    let (count_mark, count) = if (1..=MAX_SEGMENTS).contains(&count) {
        (' ', count.to_string())
    } else {
        ('!', format!("{count}, an image has 1 to {MAX_SEGMENTS}"))
    };
    let entry = image.entry();
    let (entry_mark, place) = match image.entry_offset() {
        Some(_) => (' ', ""),
        None => ('!', ", in no segment"),
    };
    let mut rows = vec![
        field(count_mark, 1, 1, "Segments", &count),
        field(' ', 2, 1, "Flash mode", mode(image.byte(2))),
        field(' ', 3, 1, "Flash memory", &flash(image.chip, image.byte(3))),
        field(
            entry_mark,
            4,
            4,
            "Entry point",
            &format!("{entry:08X}{place}"),
        ),
    ];
    let name = image.chip.name().unwrap_or("unknown chip");
    if image.chip == Chip::Esp8266 {
        rows.push(format!("           {:<29} {name}", "Chip"));
    } else {
        let (digest_mark, digest) = if !image.has_digest() {
            (' ', "none")
        } else if image.digest_is_whole() {
            (' ', "at the end, not checked")
        } else {
            ('!', "the image ends too early")
        };
        let chip = if image.chip.profile().is_some() || image.chip.name().is_none() {
            name.into()
        } else {
            format!("{name}, RISC-V")
        };
        rows.push(field(' ', 12, 2, "Chip", &chip));
        for (at, length, name, text) in revisions(image) {
            rows.push(field(' ', at, length, name, &text));
        }
        rows.push(field(digest_mark, 23, 1, "SHA-256", digest));
    }
    rows.push(match (checksum, image.checksum) {
        (Checksum::Sum { found, expected }, Some(at)) => {
            let (mark, result) = if found == expected {
                (' ', "correct".to_owned())
            } else {
                ('!', format!("WRONG, the segments give {expected:02X}"))
            };
            format!(
                "{mark}{at:08X}  {:<16} {found:02X}{:<10} {result}",
                "Checksum", ""
            )
        }
        (Checksum::TooLarge, Some(at)) => {
            format!(" {at:08X}  {:<29} not checked, above 16 MB", "Checksum")
        }
        _ => format!("!          {:<29} the image ends before it", "Checksum"),
    });
    rows.push(String::new());
    let length = image.end - image.start;
    rows.push(format!(" Image  {shown}, the file has {}", images.0.len()));
    rows.push(format!(
        " Bytes  {:08X}-{:08X}, {length} bytes",
        image.start,
        image.end.saturating_sub(1)
    ));
    let height = rows.len() as u16 + FRAME;
    let _ = writeln!(
        out,
        "W dialog {HEADER_COLUMNS} {height}  ESP application image "
    );
    for row in rows.iter().take(body(height, view)) {
        let _ = writeln!(out, "T plain {}", row.trim_end());
    }
}

/// What a row says about a segment besides its numbers.
fn remark(image: &Image, segment: &Segment) -> (char, String) {
    let memory = image
        .chip
        .memory(segment.address)
        .map_or("", |memory| memory.name);
    let cut = segment.present < segment.length.into();
    match segment.place {
        Place::Padding if cut => ('!', "padding cut".into()),
        Place::Padding => (' ', "padding".into()),
        Place::Empty => (' ', "no bytes".into()),
        Place::Taken => ('!', "addresses in use".into()),
        Place::Outside => ('!', "above 32 bits".into()),
        Place::Mapped if cut => ('!', format!("{memory} cut").trim().into()),
        Place::Mapped => (' ', memory.into()),
    }
}

fn segments(out: &mut String, image: &Image, selected: usize, view: View) {
    let count = image.segments.len();
    let height = TABLE_ROWS.min(count as u16) + FRAME;
    let _ = writeln!(
        out,
        "W table {SEGMENT_COLUMNS} {height}    No  Offset    Size      Addresses          Memory "
    );
    let chip = image.chip.name().unwrap_or("Unknown chip");
    let _ = writeln!(out, "B  {chip}  {}/{count} ", selected + 1);
    for row in visible(count, selected, height, view) {
        let Some(segment) = image.segments.get(row) else {
            break;
        };
        let role = if row == selected { "selected" } else { "plain" };
        let (mark, remark) = remark(image, segment);
        let text = format!(
            "{mark}{row:>3}  {:08X}  {:08X}  {:08X}-{:08X}  {remark}",
            segment.start,
            segment.length,
            segment.address,
            segment.last()
        );
        let _ = writeln!(out, "R {row} {role} {}", text.trim_end());
    }
}

fn list(out: &mut String, images: &Images, shown: usize, selected: usize, view: View) {
    let count = images.0.len();
    let height = TABLE_ROWS.min(count as u16) + FRAME;
    let _ = writeln!(
        out,
        "W table {IMAGE_COLUMNS} {height}    No  Offset    Size      Entry     Chip "
    );
    let _ = writeln!(out, "B  {}/{count} ", selected + 1);
    for row in visible(count, selected, height, view) {
        let Some(image) = images.0.get(row) else {
            break;
        };
        let role = if row == selected { "selected" } else { "plain" };
        // The mark of the list that Shift+F8 opens.
        let mark = if row == shown { '*' } else { ' ' };
        let chip = image.chip.name().unwrap_or("unknown");
        let _ = writeln!(
            out,
            "R {row} {role} {mark}{row:>3}  {:08X}  {:08X}  {:08X}  {chip}",
            image.start,
            image.end - image.start,
            image.entry()
        );
    }
}
