//! Draws the pages of the panel as windows of the editor, from back to front:
//! the header, the page over it and the list of values over that.

use super::{Call, Effects, Page, Panel, Reply, TileColors, stride};
use crate::cartridge::{Banks, Cartridge, Domain, Mapping, VECTOR_NAMES};
use crate::chr::Tile;
use crate::header;
use crate::profile::{Asset, AssetKind, Background, NametableCell, Profile, Rgb, attribute_index};
use crate::screen::{Form, Line, Role, Screen, Window, visible};
use crate::text::wrapped;

const HEADER_COLUMNS: u16 = 74;
pub(super) const RESOURCE_COLUMNS: u16 = 76;

fn number(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".into(), |value| value.to_string())
}

const fn yes(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn row(selected: bool, text: &str) -> Line {
    let role = if selected {
        Role::Selected
    } else {
        Role::Plain
    };
    Line::new(role, text)
}

fn destination(mapping: Mapping) -> String {
    let status = mapping.status.label();
    match mapping.file {
        Some(file) => format!("FO {file:08X}  PRG {} {status}", number(mapping.bank)),
        None => status.into(),
    }
}

/// A label on the left and its value on the right.
fn pair(label: &str, value: &str, width: usize) -> String {
    let taken = value.chars().count().min(width);
    let room = width.saturating_sub(taken + 1);
    let label: String = label.chars().take(room).collect();
    let value: String = value.chars().take(taken).collect();
    format!("{label:<0$}{value}", width - taken)
}

/// The two columns of a header window. A narrow window has them one under
/// the other. Returns the rows that they take.
fn columns(window: &mut Window, left: usize, right: usize, rows: &[[(&str, String); 2]]) -> usize {
    if window.width >= left + right + 5 {
        for (y, [first, second]) in rows.iter().enumerate() {
            let first = pair(first.0, &first.1, left);
            let second = pair(second.0, &second.1, right);
            window.text(y, &format!(" {first} \u{2502} {second}"));
        }
        rows.len()
    } else {
        for (y, (label, value)) in rows.iter().flatten().enumerate() {
            let text = pair(label, value, window.width);
            window.text(y, &text);
        }
        rows.len() * 2
    }
}

fn vectors(window: &mut Window, y: usize, cartridge: &Cartridge, banks: Banks) {
    // The bank table has nine fewer columns than the cartridge summary.
    let width = if window.width < 68 { 7 } else { 13 };
    window.text(
        y,
        &format!(
            "   {:<width$} {:<8}    CPU    Destination",
            "Vector", "Source"
        ),
    );
    for (index, vector) in cartridge.vectors(banks).into_iter().enumerate() {
        let details = vector.map_or_else(
            || "unavailable".into(),
            |vector| {
                format!(
                    "{:08X}   ${:04X}   {}",
                    vector.source,
                    vector.address,
                    destination(vector.target)
                )
            },
        );
        let name = VECTOR_NAMES[index];
        window.text(
            y + 1 + index,
            &format!(" {} {name:<width$} {details}", index + 1),
        );
    }
}

impl Panel {
    /// Draw what the state shows and add what the key does.
    pub(super) fn draw(&self, call: &mut Call<'_>, effects: Effects) -> Reply {
        let mut screen = Screen::new(call.view.columns, call.view.rows);
        self.header(call, &mut screen);
        let drawn = match self.page {
            Page::Header => Ok(()),
            Page::Flags => {
                flags(call.cartridge(), &mut screen);
                Ok(())
            }
            Page::Fields => {
                self.fields(call.cartridge(), &mut screen);
                Ok(())
            }
            Page::Structures => {
                self.structures(call, &mut screen);
                Ok(())
            }
            Page::Banks => {
                self.banks(call, &mut screen);
                Ok(())
            }
            Page::Tiles => self.tiles(call, &mut screen, effects.tile),
            Page::Resources => self.resources(call, &mut screen),
        };
        if let Some((field, selected)) = self.choice {
            let options = field.options();
            let mut window = screen
                .window(Form::List, 26, options.len() as u16 + 4)
                .title(&format!(" {} ", field.name()));
            for (y, item) in visible(window.height, selected, options.len()).enumerate() {
                window.put(y, row(item == selected, options[item]).item(item));
            }
            screen.show(window);
        }
        for key in self.functions(call) {
            match key.reason {
                Some(reason) => screen.gray_key(key.slot, key.label, reason),
                None => screen.key(key.slot, key.label, key.description),
            }
        }
        if let Some(message) = &effects.message {
            screen.message(message);
        }
        let mut derived = Vec::new();
        if let Some(alert) = effects.alert.or_else(|| drawn.err()) {
            screen.alert(&alert);
        } else if let Some(proposal) = &effects.proposal {
            screen.edit(&proposal.changes, &proposal.review);
            screen.action(super::Action::Offset(
                proposal.first_change,
                super::Mode::Hex,
            ));
            screen.notice("NES edit staged");
        } else if let Some(prompt) = &effects.prompt {
            screen.prompt(prompt);
            derived = effects.derived;
        } else if let Some(action) = effects.action {
            screen.action(action);
        }
        Reply {
            text: screen.finish(),
            derived,
        }
    }

    fn header(&self, call: &Call<'_>, screen: &mut Screen) {
        let cartridge = call.cartridge();
        let notes = &call.image.notes;
        let trailing = if cartridge.miscellaneous_roms.unwrap_or(0) == 0 {
            "Trailing"
        } else {
            "Misc ROM"
        };
        let sections = [
            ("Trainer", cartridge.trainer),
            ("PRG-ROM", Some(cartridge.prg)),
            ("CHR-ROM", Some(cartridge.chr)),
            (trailing, cartridge.trailing),
        ];
        let count = sections.iter().filter(|(_, span)| span.is_some()).count() as u16;
        let narrow = screen.columns < HEADER_COLUMNS;
        let rows = if narrow { 22 } else { 16 } + count + if notes.is_empty() { 0 } else { 3 };
        let mut window = screen.window(Form::Dialog, HEADER_COLUMNS, rows);
        let mut mapper = number(cartridge.mapper);
        if let Some(submapper) = cartridge.submapper {
            mapper.push_str(&format!(" / {submapper}"));
        }
        let backed = |ram, nvram| format!("{} / {}", number(ram), number(nvram));
        let first = columns(
            &mut window,
            32,
            31,
            &[
                [
                    ("Format", format!("{} cartridge", cartridge.version.label())),
                    ("Board", cartridge.profile.board().into()),
                ],
                [
                    ("Mapper / sub", mapper),
                    ("Console", cartridge.console_label().into()),
                ],
                [
                    ("Mirroring", cartridge.mirroring.label().into()),
                    ("Timing", cartridge.timing_label().into()),
                ],
                [
                    (
                        "PRG RAM / NV",
                        backed(cartridge.prg_ram, cartridge.prg_nvram),
                    ),
                    (
                        "CHR RAM / NV",
                        backed(cartridge.chr_ram, cartridge.chr_nvram),
                    ),
                ],
                [
                    ("Battery", yes(cartridge.battery).into()),
                    ("Misc ROMs", number(cartridge.miscellaneous_roms)),
                ],
                [
                    (
                        "PRG banks",
                        format!("{} x 16K", cartridge.bank_count(Domain::Prg)),
                    ),
                    (
                        "CHR banks",
                        format!("{} x 8K", cartridge.bank_count(Domain::Chr)),
                    ),
                ],
            ],
        );
        window.text(
            first,
            &format!(
                " {:<10} {:>12} {:>20} {:>20}",
                "Section", "File offset", "Declared", "Available"
            ),
        );
        let mut y = first + 1;
        let spans = sections.into_iter().filter_map(|(name, span)| {
            span.map(|span| (name, span.start, span.declared, span.available))
        });
        for (name, start, declared, available) in
            std::iter::once(("Header", 0, 16, 16)).chain(spans)
        {
            let marker = if available < declared { '!' } else { ' ' };
            let start = format!("{start:08X}");
            window.text(
                y,
                &format!("{marker}{name:<10} {start:>12} {declared:>20} {available:>20}"),
            );
            y += 1;
        }
        vectors(&mut window, y, cartridge, call.banks);
        if !notes.is_empty() {
            let index = self.note.min(notes.len() - 1);
            // The note takes the last rows even on a short screen.
            let top = (y + 4).min(window.height.saturating_sub(3));
            let note = format!("Note {}/{}  {}", index + 1, notes.len(), notes[index]);
            let lines = wrapped(&note, window.width.saturating_sub(2));
            for at in 0..3 {
                let text = lines.get(at).map_or("", String::as_str);
                window.text(top + at, &format!(" {text}"));
            }
        }
        screen.show(window);
    }

    fn fields(&self, cartridge: &Cartridge, screen: &mut Screen) {
        let mut window = screen.window(Form::Fields, 76, screen.rows.saturating_sub(4));
        for (y, item) in visible(window.height, self.row, header::ROWS).enumerate() {
            let at = header::byte(item);
            let byte = cartridge.header[at];
            let (name, decoded) = header::describe(item, cartridge);
            let text = format!("{at:08X}: {name:<35} {byte:02X}/{byte:08b} {decoded}");
            window.put(y, row(item == self.row, &text).item(item));
        }
        screen.show(window);
    }

    fn structures(&self, call: &Call<'_>, screen: &mut Screen) {
        let mut window = screen
            .window(Form::Table, 74, screen.rows.saturating_sub(4))
            .title(" Record                     Source       Target       Bytes ")
            .bottom(" NES structures ");
        let records = &call.image.structures;
        for (y, item) in visible(window.height, self.structure, records.len()).enumerate() {
            let record = &records[item];
            let target = record.target(call.cartridge(), call.banks).map_or_else(
                || "unavailable".into(),
                |range| format!("{:08X}     {}", range.offset, range.len),
            );
            let text = format!(
                " {:<26} {:08X}     {target}",
                record.name, record.record.offset
            );
            window.put(y, row(item == self.structure, &text).item(item));
        }
        screen.show(window);
    }

    fn banks(&self, call: &Call<'_>, screen: &mut Screen) {
        let cartridge = call.cartridge();
        let domain = self.domain();
        let kind = domain.label();
        let count = cartridge.bank_count(domain);
        let shown = if count == 0 { 0 } else { self.bank + 1 };
        let mut window = screen
            .window(Form::Table, 67, 16)
            .title(&format!(
                " {kind} bank  Offset     Size      Inspection window "
            ))
            .bottom(&format!(
                " {}  {}    {kind} {shown}/{count} ",
                cartridge.version.label(),
                cartridge.profile.board()
            ));
        if count == 0 {
            window.text(0, &format!(" No physical {kind}-ROM banks"));
        }
        let mapped = [
            ("CPU $8000-BFFF", cartridge.cpu(call.banks, 0x8000)),
            ("CPU $C000-FFFF", cartridge.cpu(call.banks, 0xC000)),
            ("PPU $0000-1FFF", cartridge.ppu(call.banks, 0)),
        ];
        // At most 2^64 banks are declared, but only these few are drawn.
        let room = window.height.min(4) as u64;
        let first = self
            .bank
            .saturating_sub(room / 2)
            .min(count.saturating_sub(room));
        for (y, bank) in (first..count).take(room as usize).enumerate() {
            let text = match cartridge.bank_range(domain, bank) {
                Some(range) => {
                    let windows = mapped
                        .iter()
                        .map(|(_, mapping)| mapping)
                        .filter(|mapping| mapping.domain == domain && mapping.bank == Some(bank))
                        .map(|mapping| {
                            format!("${:04X} {}", mapping.address, mapping.status.label())
                        })
                        .collect::<Vec<_>>()
                        .join("  ");
                    format!(
                        "{bank:>8}  {:08X}  {:>6}     {windows}",
                        range.offset, range.len
                    )
                }
                None => format!(" {bank:>7}      incomplete"),
            };
            let mut line = row(self.bank == bank, &text);
            if let Ok(item) = u16::try_from(bank) {
                line = line.item(usize::from(item));
            }
            window.put(y, line);
        }
        for (index, (label, mapping)) in mapped.into_iter().enumerate() {
            let at = mapping
                .file
                .map_or_else(|| "-".into(), |file| format!("FO {file:08X}"));
            window.text(
                5 + index,
                &format!(
                    " {label}   {} {:>4}    {:<12}  {at}",
                    mapping.domain.label(),
                    number(mapping.bank),
                    mapping.status.label()
                ),
            );
        }
        vectors(&mut window, 8, cartridge, call.banks);
        screen.show(window);
    }

    fn tiles(
        &self,
        call: &mut Call<'_>,
        screen: &mut Screen,
        changed: Option<Tile>,
    ) -> Result<(), String> {
        let bank = self.tile_bank(call);
        let backed = self.tile_offset(call).is_some();
        let mut window = screen
            .window(Form::Table, 74, if backed { 17 } else { 5 })
            .title(" NES CHR tiles ");
        let Some(bank) = bank.filter(|_| backed) else {
            window.text(
                0,
                if bank.is_none() {
                    " Select a CNROM CHR bank first"
                } else if call.cartridge().chr.declared == 0 {
                    " No CHR-ROM. RAM has no tile bytes in the file"
                } else {
                    " CHR-ROM bytes are incomplete"
                },
            );
            screen.show(window);
            return Ok(());
        };
        let read = Tile::read(&mut *call.source, &call.image.cartridge, bank, self.tile);
        let (offset, original) = match read {
            Ok(read) => read,
            Err(error) => {
                screen.show(window);
                return Err(error);
            }
        };
        let tile = changed.unwrap_or(original);
        window.text(
            0,
            &format!(
                " CHR bank {bank}    Tile {:03} / 511     FO {offset:08X}    16 bytes",
                self.tile
            ),
        );
        self.tile_rows(&mut window, tile);
        if let Some(pixel) = Tile::pixel_source(offset, self.x, self.y) {
            window.text(
                11,
                &format!(
                    " Pixel ({},{})    Mask {:02X}    L {:08X}     H {:08X}",
                    self.x, self.y, pixel.mask, pixel.low, pixel.high
                ),
            );
        }
        let profile = self.profile.as_ref();
        let provenance = match (&self.tile_colors, profile.map(|p| (p.preview_palette, p))) {
            (
                Some(TileColors {
                    palette, source, ..
                }),
                _,
            ) => format!(" Preview from {palette}   Palette FO {source:08X}"),
            (None, Some((Some(_), profile))) => format!(" Preview palette from {}", profile.name),
            _ => " Indices only. No palette selected".into(),
        };
        window.text(12, &provenance);
        screen.show(window);
        Ok(())
    }

    /// The picture, the color indices and both bitplanes of a tile.
    fn tile_rows(&self, window: &mut Window, tile: Tile) {
        let palette: Option<[Rgb; 4]> = self
            .tile_colors
            .as_ref()
            .map(|preview| preview.colors)
            .or_else(|| self.profile.as_ref()?.preview_palette);
        let heading = if palette.is_some() {
            " Preview palette       Color indices                 Lo   Hi"
        } else {
            " Index shading         Color indices                 Lo   Hi"
        };
        window.put(1, Line::new(Role::Heading, heading));
        for y in 0..8 {
            let mut line = Line::plain("  ");
            for x in 0..8 {
                let index = usize::from(tile.pixel(x, y).unwrap_or_default());
                match palette {
                    Some(palette) => line.colors("  ", None, palette[index]),
                    None => line.push(
                        [
                            "  ",
                            "\u{2591}\u{2591}",
                            "\u{2592}\u{2592}",
                            "\u{2588}\u{2588}",
                        ][index],
                    ),
                }
            }
            line.push("    ");
            for x in 0..8 {
                let index = tile.pixel(x, y).unwrap_or_default();
                if (x, y) == (self.x, self.y) {
                    line.role(&format!("[{index}]"), Role::Selected);
                } else {
                    line.push(&format!(" {index} "));
                }
            }
            line.push("       ");
            let at = usize::from(y);
            let planes = format!("{:02X}   {:02X}", tile.planes[at], tile.planes[at + 8]);
            if y == self.y {
                line.role(&planes, Role::Heading);
            } else {
                line.push(&planes);
            }
            window.put(at + 2, line);
        }
    }

    fn resources(&self, call: &mut Call<'_>, screen: &mut Screen) -> Result<(), String> {
        let (Some(profile), Some(asset)) = (&self.profile, call.assets.get(self.asset)) else {
            let mut window = screen.window(Form::Dialog, 48, 5).title(" NES assets ");
            window.text(
                0,
                if self.profile.is_none() {
                    " No asset profile selected"
                } else {
                    " No resources in this profile"
                },
            );
            screen.show(window);
            return Ok(());
        };
        let title = if self.cursor.focused {
            format!(" {}    {} ", asset.name, asset.kind.label())
        } else {
            " Offset     Bytes    PRG  Type                 Name ".into()
        };
        let mut window = screen
            .window(Form::Table, RESOURCE_COLUMNS, screen.rows.saturating_sub(4))
            .title(&title)
            .bottom(&format!(
                " Asset {}/{}   {}  v{} ",
                self.asset + 1,
                call.assets.len(),
                profile.name,
                profile.version
            ));
        let drawn = if self.cursor.focused {
            self.open_resource(call, &mut window)
        } else {
            for (y, item) in visible(window.height, self.asset, call.assets.len()).enumerate() {
                let asset = &call.assets[item];
                let text = format!(
                    "{:08X} {:>7}  {:>5}  {:<19}  {}",
                    asset.source.offset,
                    asset.source.len,
                    asset.bank,
                    asset.kind.short_label(),
                    asset.name
                );
                window.put(y, row(item == self.asset, &text).item(item));
            }
            Ok(())
        };
        screen.show(window);
        drawn
    }

    fn open_resource(&self, call: &mut Call<'_>, window: &mut Window) -> Result<(), String> {
        let (Some(profile), Some(asset)) = (&self.profile, call.assets.get(self.asset)) else {
            return Ok(());
        };
        let bytes = asset.shown(&mut *call.source)?;
        if self.cursor.graphic && window.width >= 8 && window.height >= 8 {
            let background = profile.background(
                &mut *call.source,
                &call.image.cartridge,
                &call.assets,
                &asset.name,
            )?;
            if let Some(background) = background {
                self.background(window, &bytes, &background);
                return Ok(());
            }
        }
        let start = asset.source.offset;
        window.put(
            0,
            Line::new(Role::Heading, &self.summary(asset, &bytes, window.width)),
        );
        match &asset.kind {
            AssetKind::Nametable => self.nametable(window, start, &bytes),
            AssetKind::PointerTable { .. } => {
                let pointers =
                    asset.pointers(&mut *call.source, &call.image.cartridge, call.banks)?;
                window.text(1, "    #   Source     CPU     Destination");
                let room = window.height.saturating_sub(2);
                for (y, item) in visible(room, self.cursor.index, pointers.len()).enumerate() {
                    let target = pointers[item];
                    let text = format!(
                        " {item:>4}   {:08X}   ${:04X}   {}",
                        start + item as u64 * 2,
                        target.address,
                        destination(target)
                    );
                    window.put(y + 2, row(item == self.cursor.index, &text).item(item));
                }
            }
            AssetKind::Text { .. } => self.text_bytes(window, &asset.kind, &bytes),
            AssetKind::Palette => {
                window.text(1, " 32 palette indices, shown as stored");
                self.hex_bytes(window, &asset.kind, &bytes, false);
                if window.width >= 60 && !profile.preview_rgb.is_empty() {
                    swatches(window, profile, &bytes);
                }
            }
            AssetKind::RlePairs { .. } => {
                window.text(
                    1,
                    &format!(" RLE pairs   {} decoded bytes   View only", bytes.len()),
                );
                self.hex_bytes(window, &asset.kind, &bytes, true);
            }
        }
        Ok(())
    }

    /// Where the resource is, and the byte under the cursor if there is room.
    fn summary(&self, asset: &Asset, bytes: &[u8], width: usize) -> String {
        let summary = format!(
            " PRG bank {}   FO {:08X}   {} bytes",
            asset.bank, asset.source.offset, asset.source.len
        );
        let single = matches!(asset.kind, AssetKind::Text { .. } | AssetKind::Palette);
        let Some(byte) = bytes.get(self.cursor.index).filter(|_| single) else {
            return summary;
        };
        let offset = asset.source.offset + self.cursor.index as u64;
        let selected = format!("{offset:08X} = {byte:02X}");
        if width >= summary.len() + 9 + selected.len() {
            format!("{summary}    Byte {selected}")
        } else if width >= 6 + selected.len() {
            format!(" Byte {selected}")
        } else {
            selected
        }
    }

    fn nametable(&self, window: &mut Window, start: u64, bytes: &[u8]) {
        let Some(cell) = NametableCell::read(bytes, self.cursor.x, self.cursor.y) else {
            return;
        };
        let (cx, cy) = (usize::from(self.cursor.x), usize::from(self.cursor.y));
        window.text(
            1,
            &format!(
                " Cell ({cx},{cy}): tile {:02X}, palette {}   G {:08X}   A {:08X}",
                cell.tile,
                cell.palette,
                start + (cy * 32 + cx) as u64,
                start + attribute_index(self.cursor.x, self.cursor.y) as u64
            ),
        );
        let width = (window.width.saturating_sub(4) / 4).clamp(1, 16);
        let height = window.height.saturating_sub(2).clamp(1, 12);
        let rows = visible(height, cy, 30);
        let cells = visible(width, cx, 32);
        for (y, r) in rows.enumerate() {
            let mut line = Line::plain(&format!("{r:02} "));
            for c in cells.clone() {
                let value = bytes[r * 32 + c];
                if (cx, cy) == (c, r) {
                    line.role(&format!("[{value:02X}]"), Role::Selected);
                } else {
                    line.push(&format!(" {value:02X} "));
                }
            }
            window.put(y + 2, line);
        }
    }

    /// One cell for each source byte, also for bytes that are not text.
    fn text_bytes(&self, window: &mut Window, kind: &AssetKind, bytes: &[u8]) {
        let stride = stride(kind, window.width);
        let room = window.height.saturating_sub(1);
        let rows = visible(
            room,
            self.cursor.index / stride,
            bytes.len().div_ceil(stride),
        );
        for (y, n) in rows.enumerate() {
            let at = n * stride;
            let mut line = Line::plain(&format!(" {at:03X}  "));
            for (index, &byte) in (at..).zip(&bytes[at..bytes.len().min(at + stride)]) {
                let glyph = if byte.is_ascii_graphic() || byte == b' ' {
                    char::from(byte)
                } else {
                    '.'
                };
                if index == self.cursor.index {
                    line.role(&glyph.to_string(), Role::Selected);
                } else {
                    line.push(&glyph.to_string());
                }
            }
            window.put(y + 1, line);
        }
    }

    /// Pairs of digits. The cursor is a byte, or a whole row of decoded ones.
    fn hex_bytes(&self, window: &mut Window, kind: &AssetKind, bytes: &[u8], by_row: bool) {
        let stride = stride(kind, window.width);
        let room = window.height.saturating_sub(2);
        let selected = self.cursor.index / stride;
        let rows = visible(room, selected, bytes.len().div_ceil(stride));
        for (y, n) in rows.enumerate() {
            let at = n * stride;
            let mut line = row(by_row && n == selected, &format!(" {at:03X} "));
            for (index, &byte) in (at..).zip(&bytes[at..bytes.len().min(at + stride)]) {
                line.push(" ");
                let digits = format!("{byte:02X}");
                if !by_row && index == self.cursor.index {
                    line.role(&digits, Role::Selected);
                } else {
                    line.push(&digits);
                }
            }
            window.put(y + 2, line);
        }
    }

    /// A few cells of a nametable in the declared colors, two pixels in each
    /// character.
    fn background(&self, window: &mut Window, bytes: &[u8], background: &Background) {
        let columns = (window.width / 8).min(8);
        let rows = (window.height.saturating_sub(4) / 4).min(3);
        if columns == 0 || rows == 0 {
            return;
        }
        let (x, y) = (usize::from(self.cursor.x), usize::from(self.cursor.y));
        let shown = visible(columns, x, 32);
        let left = shown.start;
        let margin = (window.width - columns * 8) / 2;
        window.put(
            0,
            Line::new(
                Role::Heading,
                &format!(" Palette    {}   (preview RGB)", background.spec.palette),
            ),
        );
        for (r, cell_y) in visible(rows, y, 30).enumerate() {
            for half in 0..4_u8 {
                let mut line = Line::plain(&" ".repeat(margin.saturating_sub(1)));
                let edge = |line: &mut Line| {
                    if cell_y == y && margin != 0 {
                        line.role("\u{2502}", Role::Selected);
                    } else if margin != 0 {
                        line.push(" ");
                    }
                };
                edge(&mut line);
                for cell_x in shown.clone() {
                    let Some(cell) = NametableCell::read(bytes, cell_x as u8, cell_y as u8) else {
                        return;
                    };
                    let tile = background.tile(cell.tile);
                    let colors = background.swatches(cell);
                    let color = |x, y| colors[usize::from(tile.pixel(x, y).unwrap_or_default())];
                    for px in 0..8 {
                        let (top, bottom) = (color(px, half * 2), color(px, half * 2 + 1));
                        line.colors("\u{2580}", Some(top), bottom);
                    }
                }
                edge(&mut line);
                window.put(2 + r * 4 + usize::from(half), line);
            }
        }
        let indent = " ".repeat((x - left) * 8 + margin);
        let edge = "\u{2500}".repeat(6);
        let end = 2 + rows * 4;
        window.text(1, &format!("{indent}\u{256d}{edge}\u{256e}"));
        window.text(end, &format!("{indent}\u{2570}{edge}\u{256f}"));
        if let Some(cell) = NametableCell::read(bytes, self.cursor.x, self.cursor.y) {
            window.text(
                end + 1,
                &format!(
                    " Cell ({x},{y})    Tile {:02X}    CHR {}   Pattern FO {:08X}",
                    cell.tile,
                    background.spec.chr_bank,
                    background.pattern_source + u64::from(cell.tile) * 16
                ),
            );
        }
    }
}

/// The colors of a palette in the order of its bytes.
fn swatches(window: &mut Window, profile: &Profile, bytes: &[u8]) {
    window.put(
        5,
        Line::new(Role::Heading, " Preview RGB   /   Stored order"),
    );
    for (n, codes) in bytes.chunks(16).enumerate() {
        let mut blocks = Line::plain(&format!(" {:03X}  ", n * 16));
        let mut numbers = String::from("      ");
        for (index, &code) in codes.iter().enumerate() {
            if index > 0 && index % 4 == 0 {
                blocks.push("  ");
                numbers.push_str("  ");
            }
            blocks.colors("   ", None, profile.color(code));
            numbers.push_str(&format!("{code:02X} "));
        }
        window.put(6 + n * 3, blocks);
        window.text(7 + n * 3, &numbers);
    }
}

fn flags(cartridge: &Cartridge, screen: &mut Screen) {
    const COLUMNS: u16 = 65;
    let rows = if screen.columns < COLUMNS { 10 } else { 7 };
    let mut window = screen.window(Form::Dialog, COLUMNS, rows);
    let bits = |byte: u8| format!("{byte:02X}/{byte:08b}");
    columns(
        &mut window,
        27,
        27,
        &[
            [
                ("Flags 6", bits(cartridge.header[6])),
                ("Flags 7", bits(cartridge.header[7])),
            ],
            [
                ("Mirroring", cartridge.mirroring.label().into()),
                ("Console", cartridge.console_label().into()),
            ],
            [
                ("Battery", yes(cartridge.battery).into()),
                ("Trainer", yes(cartridge.trainer.is_some()).into()),
            ],
        ],
    );
    screen.show(window);
}
