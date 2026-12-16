//! Use the same inset dialogs, header columns and selection colors as F8.

use hiewbie_core::formats::nes::{MappingStatus, Version};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::super::modal_keys::Bar;
use super::super::mouse::ListFrame;
use super::super::render::{
    DialogSurface, ERROR_PANEL, FOCUSED_ROW, HEADER, PANEL, centered_table, dimmed_dialog_layout,
    render_compact_alert, render_header_columns_with_widths, row,
};
use super::{
    AddressDomain, AssetKind, AssetView, BackgroundPreview, BankContext, Cartridge, Input,
    KeyModifiers, MapperProfile, Mapping, NametableCell, Page, Panel, Pending, Tile, header,
    modal_keys,
};

const LIST_ROW: Style = HEADER.fg(Color::Blue);
const EDIT_FRAME: Style = Style::new().fg(Color::Black).bg(Color::Magenta);
const EDIT_ROW: Style = EDIT_FRAME.fg(Color::White);

fn line<'a>(frame: &mut Frame<'_>, area: Rect, y: u16, text: impl Into<Line<'a>>, style: Style) {
    if y < area.height && area.width != 0 {
        frame.render_widget(Paragraph::new(text.into()).style(style), row(area, y));
    }
}

fn number(n: Option<impl ToString>) -> String {
    n.map_or_else(|| "-".into(), |value| value.to_string())
}

fn board(cart: &Cartridge) -> &'static str {
    match cart.profile {
        MapperProfile::Nrom => "NROM",
        MapperProfile::Uxrom => "UxROM",
        MapperProfile::Cnrom => "CNROM",
        MapperProfile::Unqualified => "unqualified",
    }
}

fn status(mapping: Mapping) -> &'static str {
    match mapping.status {
        MappingStatus::Fixed => "fixed",
        MappingStatus::Selected => "selected",
        MappingStatus::Unresolved => "unresolved",
        MappingStatus::Io => "I/O",
        MappingStatus::Ram => "RAM",
        MappingStatus::Missing => "missing",
        MappingStatus::Unqualified => "unqualified",
    }
}

fn destination(mapping: Mapping) -> String {
    match mapping.file {
        Some(file) => format!(
            "FO {:08X}  PRG {} {}",
            file.get(),
            number(mapping.bank),
            status(mapping)
        ),
        None => status(mapping).into(),
    }
}

fn vectors(
    frame: &mut Frame<'_>,
    body: Rect,
    y: u16,
    cart: &Cartridge,
    context: BankContext,
    style: Style,
) {
    // The bank table has nine fewer columns than the cartridge summary.
    let width = if body.width < 68 { 7 } else { 13 };
    line(
        frame,
        body,
        y,
        format!(
            "   {:<width$} {:<8}    CPU    Destination",
            "Vector", "Source"
        ),
        style,
    );
    for (i, vector) in cart.vector_entries(context).into_iter().enumerate() {
        let name = ["NMI", "Reset", "IRQ/BRK"][i];
        let details = vector.map_or_else(
            || "unavailable".into(),
            |v| {
                format!(
                    "{:08X}   ${:04X}   {}",
                    v.source.get(),
                    v.address,
                    destination(v.target)
                )
            },
        );
        line(
            frame,
            body,
            y + 1 + i as u16,
            format!(" {} {name:<width$} {details}", i + 1),
            style,
        );
    }
}

pub(in crate::terminal) fn render_header(
    frame: &mut Frame<'_>,
    area: Rect,
    cart: &Cartridge,
    context: BankContext,
    notes: &[String],
    selected: usize,
) -> ListFrame {
    let sections = [
        ("Trainer", cart.trainer),
        ("PRG-ROM", Some(cart.prg)),
        ("CHR-ROM", Some(cart.chr)),
        (
            if cart.miscellaneous_roms.unwrap_or(0) == 0 {
                "Trailing"
            } else {
                "Misc ROM"
            },
            cart.trailing,
        ),
    ];
    let count = sections.iter().filter(|(_, s)| s.is_some()).count() as u16;
    let height =
        if area.width < 74 { 22 } else { 16 } + count + if notes.is_empty() { 0 } else { 3 };
    let surface = dimmed_dialog_layout(frame, area, 74, height, "", PANEL);
    let body = surface.content;
    let mut mapper = number(cart.mapper);
    if let Some(sub) = cart.submapper {
        mapper.push_str(&format!(" / {sub}"));
    }
    let columns = [
        [
            ("Format", format!("{} cartridge", cart.version.label())),
            ("Board", board(cart).into()),
        ],
        [
            ("Mapper / sub", mapper),
            ("Console", cart.console_label().to_owned()),
        ],
        [
            ("Mirroring", cart.mirroring.label().into()),
            ("Timing", cart.timing_label().into()),
        ],
        [
            (
                "PRG RAM / NV",
                format!("{} / {}", number(cart.prg_ram), number(cart.prg_nvram)),
            ),
            (
                "CHR RAM / NV",
                format!("{} / {}", number(cart.chr_ram), number(cart.chr_nvram)),
            ),
        ],
        [
            ("Battery", if cart.battery { "yes" } else { "no" }.into()),
            ("Misc ROMs", number(cart.miscellaneous_roms)),
        ],
        [
            ("PRG banks", format!("{} x 16K", cart.prg_bank_count())),
            ("CHR banks", format!("{} x 8K", cart.chr_bank_count())),
        ],
    ];
    let first = if body.width >= 68 { 6 } else { 12 };
    render_header_columns_with_widths(
        frame,
        Rect {
            height: body.height.min(first),
            ..body
        },
        columns,
        32,
        31,
    );
    line(
        frame,
        body,
        first,
        format!(
            " {:<10} {:>12} {:>20} {:>20}",
            "Section", "File offset", "Declared", "Available"
        ),
        PANEL,
    );
    let mut y = first + 1;
    let header = std::iter::once(("Header", 0, 16, 16));
    let spans = sections
        .into_iter()
        .filter_map(|(name, span)| span.map(|s| (name, s.start, s.declared, s.available)));
    for (name, offset, declared, available) in header.chain(spans) {
        let marker = if available < declared { '!' } else { ' ' };
        let offset = format!("{offset:08X}");
        line(
            frame,
            body,
            y,
            format!("{marker}{name:<10} {offset:>12} {declared:>20} {available:>20}"),
            PANEL,
        );
        y += 1;
    }
    vectors(frame, body, y, cart, context, PANEL);
    if !notes.is_empty() {
        let index = selected.min(notes.len() - 1);
        let y = y + 4;
        // Put the diagnostic in the available rows even on a short terminal.
        let top = y.min(body.height.saturating_sub(3));
        let text = Rect {
            x: body.x.saturating_add(1),
            y: body.y.saturating_add(top),
            width: body.width.saturating_sub(2),
            height: body.height.saturating_sub(top).min(3),
        };
        if !text.is_empty() {
            let note = format!("Note {}/{}  {}", index + 1, notes.len(), notes[index]);
            frame.render_widget(
                Paragraph::new(note)
                    .style(PANEL)
                    .wrap(ratatui::widgets::Wrap { trim: true }),
                text,
            );
        }
    }
    ListFrame::close(surface.close)
}

fn flags(frame: &mut Frame<'_>, area: Rect, cart: &Cartridge) -> ListFrame {
    let height = if area.width < 65 { 10 } else { 7 };
    let surface = dimmed_dialog_layout(frame, area, 65, height, "", PANEL);
    let body = surface.content;
    let [flags6, flags7] = [cart.header[6], cart.header[7]];
    render_header_columns_with_widths(
        frame,
        body,
        [
            [
                ("Flags 6", format!("{flags6:02X}/{flags6:08b}")),
                ("Flags 7", format!("{flags7:02X}/{flags7:08b}")),
            ],
            [
                ("Mirroring", cart.mirroring.label().into()),
                ("Console", cart.console_label().into()),
            ],
            [
                ("Battery", if cart.battery { "yes" } else { "no" }.into()),
                (
                    "Trainer",
                    if cart.trainer.is_some() { "yes" } else { "no" }.into(),
                ),
            ],
        ],
        27,
        27,
    );
    ListFrame::close(surface.close)
}

fn table_rows(body: Rect, selected: usize, count: usize) -> std::ops::Range<usize> {
    let n = usize::from(body.height);
    let first = selected.saturating_sub(n / 2).min(count.saturating_sub(n));
    first..(first + n).min(count)
}

fn render_fields(
    frame: &mut Frame<'_>,
    area: Rect,
    cart: &Cartridge,
    selected: usize,
) -> ListFrame {
    let surface = dimmed_dialog_layout(
        frame,
        area,
        76,
        area.height.saturating_sub(4),
        "",
        EDIT_FRAME,
    );
    let body = surface.content.inner(Margin::new(1, 0));
    let common = [
        "Signature / N",
        "Signature / E",
        "Signature / S",
        "Signature / EOF",
        "PRG-ROM size, low byte",
        "CHR-ROM size, low byte",
        "Mapper, mirroring, trainer, battery",
        "Mapper, format, console",
    ];
    let tail = match cart.version {
        Version::INes => [
            "PRG-RAM size",
            "TV system",
            "Unofficial flags",
            "Padding",
            "Padding",
            "Padding",
            "Padding",
            "Padding",
        ],
        Version::Nes2 => [
            "Submapper and upper mapper bits",
            "PRG-ROM and CHR-ROM size extensions",
            "PRG-RAM and NVRAM",
            "CHR-RAM and NVRAM",
            "CPU / PPU timing",
            "Console details",
            "Miscellaneous ROM count",
            "Default expansion device",
        ],
    };
    let rows = table_rows(body, selected, header::ROWS);
    for (visible, row) in rows.clone().enumerate() {
        let i = header::byte(row);
        let byte = cart.header[i];
        let (name, decoded) = match row {
            header::MIRROR => ("Mirroring", cart.mirroring.label()),
            header::BATTERY => ("Battery", if cart.battery { "yes" } else { "no" }),
            header::TIMING if cart.version == Version::Nes2 => {
                ("CPU / PPU timing", cart.timing_label())
            }
            _ => (if i < 8 { common[i] } else { tail[i - 8] }, ""),
        };
        line(
            frame,
            body,
            visible as u16,
            format!("{i:08X}: {name:<35} {byte:02X}/{byte:08b} {decoded}"),
            if row == selected {
                FOCUSED_ROW
            } else {
                EDIT_ROW
            },
        );
    }
    ListFrame::list(surface.close, body, rows)
}

pub(in crate::terminal) fn render_structures(
    frame: &mut Frame<'_>,
    area: Rect,
    cart: &Cartridge,
    context: BankContext,
    records: &[super::StructureRecord],
    selected: usize,
) -> ListFrame {
    let surface = centered_table(
        frame,
        area,
        74,
        area.height.saturating_sub(4),
        " Record                     Source       Target       Bytes ".into(),
        " NES structures ".into(),
    );
    let body = surface.content;
    let rows = table_rows(body, selected, records.len());
    for (row, i) in rows.clone().enumerate() {
        let record = &records[i];
        let target = super::structure_target(cart, context, record);
        let text = target.map_or_else(
            || "unavailable".into(),
            |span| format!("{:08X}     {}", span.offset.get(), span.len),
        );
        line(
            frame,
            body,
            row as u16,
            format!(
                " {:<26} {:08X}     {text}",
                record.name,
                record.record.offset.get()
            ),
            if i == selected { FOCUSED_ROW } else { LIST_ROW },
        );
    }
    ListFrame::list(surface.close, body, rows)
}

impl Panel {
    pub(in crate::terminal) fn render_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        modifiers: KeyModifiers,
    ) {
        modal_keys::render_layer(
            frame,
            area,
            &self.functions(),
            Bar::WideWithGrayInactive,
            modifiers,
        );
    }

    pub(in crate::terminal) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        notes: &[String],
    ) -> ListFrame {
        let header = render_header(
            frame,
            area,
            &self.cartridge,
            self.context,
            notes,
            self.header_note,
        );
        let targets = match self.page {
            Page::Header => header,
            Page::Flags => flags(frame, area, &self.cartridge),
            Page::Fields => render_fields(frame, area, &self.cartridge, self.field_row),
            Page::Banks => self.banks(frame, area),
            Page::Tiles => {
                let surface = centered_table(
                    frame,
                    area,
                    74,
                    if self.tile_cache.is_some() { 17 } else { 5 },
                    " NES CHR tiles ".into(),
                    Line::default(),
                );
                self.tiles(frame, surface.content);
                ListFrame::close(surface.close)
            }
            Page::Resources => self.assets(frame, area),
        };
        self.overlay(frame, area, targets)
    }

    fn banks(&self, frame: &mut Frame<'_>, area: Rect) -> ListFrame {
        let cart = &self.cartridge;
        let prg = self.bank_domain == AddressDomain::PrgBank;
        let bank_type = if prg { "PRG" } else { "CHR" };
        let count = self.bank_count();
        let surface = centered_table(
            frame,
            area,
            67,
            16,
            format!(" {bank_type} bank  Offset     Size      Inspection window ").into(),
            format!(
                " {}  {}    {bank_type} {}/{} ",
                cart.version.label(),
                board(cart),
                if count == 0 { 0 } else { self.bank + 1 },
                count
            )
            .into(),
        );
        let body = surface.content;
        let visible = u64::from(body.height.min(4));
        for (i, (label, mapping)) in [
            ("CPU $8000-BFFF", cart.cpu(self.context, 0x8000)),
            ("CPU $C000-FFFF", cart.cpu(self.context, 0xc000)),
            ("PPU $0000-1FFF", cart.ppu(self.context, 0)),
        ]
        .into_iter()
        .enumerate()
        {
            let kind = if i == 2 { "CHR" } else { "PRG" };
            let at = mapping
                .file
                .map_or_else(|| "-".into(), |f| format!("FO {:08X}", f.get()));
            line(
                frame,
                body,
                i as u16 + 5,
                format!(
                    " {label}   {kind} {:>4}    {:<12}  {at}",
                    number(mapping.bank),
                    status(mapping)
                ),
                LIST_ROW,
            );
        }
        let first = self
            .bank
            .saturating_sub(visible / 2)
            .min(count.saturating_sub(visible));
        if count == 0 {
            line(
                frame,
                body,
                0,
                format!(" No physical {bank_type}-ROM banks"),
                LIST_ROW,
            );
        }
        for (i, bank) in (first..count).take(visible as usize).enumerate() {
            let text = if let Some(range) = cart.bank_range(self.bank_domain, bank) {
                let windows = if prg {
                    [0x8000, 0xc000]
                        .into_iter()
                        .map(|cpu| cart.cpu(self.context, cpu))
                        .filter(|m| m.bank == Some(bank))
                        .map(|m| format!("${:04X} {}", m.address, status(m)))
                        .collect::<Vec<_>>()
                        .join("  ")
                } else {
                    let mapped = cart.ppu(self.context, 0);
                    if mapped.bank == Some(bank) {
                        format!("$0000 {}", status(mapped))
                    } else {
                        String::new()
                    }
                };
                format!(
                    "{bank:>8}  {:08X}  {:>6}     {windows}",
                    range.offset.get(),
                    range.len
                )
            } else {
                format!(" {bank:>7}      incomplete")
            };
            line(
                frame,
                body,
                i as u16,
                text,
                if self.bank == bank {
                    FOCUSED_ROW
                } else {
                    LIST_ROW
                },
            );
        }
        vectors(frame, body, 8, cart, self.context, LIST_ROW);
        let end = first + visible.min(count - first);
        match (usize::try_from(first), usize::try_from(end)) {
            (Ok(first), Ok(end)) => ListFrame::list(surface.close, body, first..end),
            _ => ListFrame::close(surface.close),
        }
    }

    fn tiles(&self, frame: &mut Frame<'_>, body: Rect) {
        let Some((offset, original)) = self.tile_cache else {
            let reason = if self.chr_bank.is_none() {
                " Select a CNROM CHR bank first"
            } else if self.cartridge.chr.declared == 0 {
                " No CHR-ROM. RAM has no tile bytes in the file"
            } else {
                " CHR-ROM bytes are incomplete"
            };
            line(frame, body, 0, reason, LIST_ROW);
            return;
        };
        let tile = match &self.pending {
            Some(Pending::Tile(edit)) => edit.after(),
            _ => original,
        };
        let palette = self
            .tile_palette
            .or_else(|| self.profile.as_ref().and_then(|p| p.preview_palette));
        line(
            frame,
            body,
            0,
            format!(
                " CHR bank {}    Tile {:03} / 511     FO {:08X}    16 bytes",
                number(self.chr_bank),
                self.tile,
                offset.get()
            ),
            LIST_ROW,
        );
        line(
            frame,
            body,
            1,
            if palette.is_some() {
                " Preview palette       Color indices                 Lo   Hi"
            } else {
                " Index shading         Color indices                 Lo   Hi"
            },
            HEADER,
        );
        for y in 0..8 {
            let mut cells = vec![Span::raw("  ")];
            for x in 0..8 {
                let value = tile.pixel(x, y).unwrap_or_default() as usize;
                if let Some(palette) = palette {
                    let [r, g, b] = palette[value];
                    cells.push(Span::styled("  ", LIST_ROW.bg(Color::Rgb(r, g, b))));
                } else {
                    cells.push(Span::raw(["  ", "░░", "▒▒", "██"][value]));
                }
            }
            cells.push(Span::raw("    "));
            for x in 0..8 {
                let value = tile.pixel(x, y).unwrap_or_default();
                if (x, y) == (self.x, self.y) {
                    cells.push(Span::styled(format!("[{value}]"), FOCUSED_ROW));
                } else {
                    cells.push(Span::raw(format!(" {value} ")));
                }
            }
            let r = usize::from(y);
            cells.push(Span::raw("       "));
            cells.push(Span::styled(
                format!("{:02X}   {:02X}", tile.planes[r], tile.planes[r + 8]),
                if y == self.y { HEADER } else { LIST_ROW },
            ));
            line(frame, body, u16::from(y) + 2, Line::from(cells), LIST_ROW);
        }
        if let Some(pixel) = Tile::pixel_source(offset, self.x, self.y) {
            line(
                frame,
                body,
                11,
                format!(
                    " Pixel ({},{})    Mask {:02X}    L {:08X}     H {:08X}",
                    self.x,
                    self.y,
                    pixel.mask,
                    pixel.low.get(),
                    pixel.high.get()
                ),
                LIST_ROW,
            );
        }
        let provenance = if self.tile_palette.is_some()
            && let Some(bg) = &self.background
        {
            format!(
                " Preview from {}   Palette FO {:08X}",
                bg.spec.palette,
                bg.palette_source.get()
            )
        } else if palette.is_some() {
            format!(
                " Preview palette from {}",
                self.profile.as_ref().map_or("", |p| &p.name)
            )
        } else {
            " Indices only. No palette selected".to_owned()
        };
        line(frame, body, 12, provenance, LIST_ROW);
    }

    fn assets(&self, frame: &mut Frame<'_>, area: Rect) -> ListFrame {
        let Some(profile) = &self.profile else {
            let surface = dimmed_dialog_layout(
                frame,
                area,
                48,
                5,
                Line::from(" NES assets ").centered(),
                PANEL,
            );
            line(
                frame,
                surface.content,
                0,
                " No asset profile selected",
                PANEL,
            );
            return ListFrame::close(surface.close);
        };
        let Some(view) = self.resources.get(self.selected) else {
            let surface = dimmed_dialog_layout(
                frame,
                area,
                48,
                5,
                Line::from(" NES assets ").centered(),
                PANEL,
            );
            line(
                frame,
                surface.content,
                0,
                " No resources in this profile",
                PANEL,
            );
            return ListFrame::close(surface.close);
        };
        let title = if self.cursor.focused {
            format!(" {}    {} ", view.name(), view.kind().label())
        } else {
            " Offset     Bytes    PRG  Type                 Name ".to_owned()
        };
        let footer = format!(
            " Asset {}/{}   {}  v{} ",
            self.selected + 1,
            self.resources.len(),
            profile.name,
            profile.version
        );
        let surface = centered_table(
            frame,
            area,
            76,
            area.height.saturating_sub(4),
            title.into(),
            footer.into(),
        );
        let body = surface.content;
        if !self.cursor.focused {
            let rows = table_rows(body, self.selected, self.resources.len());
            for (row, i) in rows.clone().enumerate() {
                let resource = &self.resources[i];
                let kind = match resource.kind() {
                    AssetKind::Nametable => "Nametable + attrs",
                    AssetKind::Palette => "Palette indices",
                    AssetKind::Text { .. } => "Text bytes",
                    AssetKind::PointerTable { .. } => "16-bit CPU pointers",
                    AssetKind::RlePairs { .. } => "RLE pairs",
                };
                line(
                    frame,
                    body,
                    row as u16,
                    format!(
                        "{:08X} {:>7}  {:>5}  {:<19}  {}",
                        resource.source().offset.get(),
                        resource.source().len,
                        resource.bank(),
                        kind,
                        resource.name()
                    ),
                    if i == self.selected {
                        FOCUSED_ROW
                    } else {
                        LIST_ROW
                    },
                );
            }
            return ListFrame::list(surface.close, body, rows);
        }
        self.asset_detail(frame, surface, view)
    }

    fn asset_detail(
        &self,
        frame: &mut Frame<'_>,
        surface: DialogSurface,
        view: &AssetView,
    ) -> ListFrame {
        let body = surface.content;
        if self.cursor.graphic
            && body.width >= 8
            && body.height >= 8
            && let Some(bg) = &self.background
        {
            self.background_preview(frame, body, bg);
            return ListFrame::close(surface.close);
        }
        let y = 0;
        let mut summary = format!(
            " PRG bank {}   FO {:08X}   {} bytes",
            view.bank(),
            view.source().offset.get(),
            view.source().len
        );
        if matches!(view.kind(), AssetKind::Text { .. } | AssetKind::Palette)
            && let Some(byte) = self.preview.get(self.cursor.index)
            && let Ok(offset) = self.source_byte(false)
        {
            let selected = format!("{:08X} = {byte:02X}", offset.get());
            summary = match usize::from(body.width) {
                width if width >= summary.len() + 9 + selected.len() => {
                    format!("{summary}    Byte {selected}")
                }
                width if width >= 6 + selected.len() => format!(" Byte {selected}"),
                _ => selected,
            };
        }
        line(frame, body, y, summary, HEADER);
        if self.preview.is_empty() {
            return ListFrame::close(surface.close);
        }
        match view.kind() {
            AssetKind::Nametable => {
                let (cx, cy) = (usize::from(self.cursor.x), usize::from(self.cursor.y));
                let index = cy * 32 + cx;
                let attr = 960 + (cy / 4) * 8 + cx / 4;
                let Some(cell) = NametableCell::read(&self.preview, self.cursor.x, self.cursor.y)
                else {
                    return ListFrame::close(surface.close);
                };
                line(
                    frame,
                    body,
                    y + 1,
                    format!(
                        " Cell ({cx},{cy}): tile {:02X}, palette {}   G {:08X}   A {:08X}",
                        cell.tile,
                        cell.palette,
                        view.source().offset.get() + index as u64,
                        view.source().offset.get() + attr as u64
                    ),
                    LIST_ROW,
                );
                let width = usize::from(body.width.saturating_sub(4) / 4).clamp(1, 16);
                let height = usize::from(body.height.saturating_sub(y + 2)).clamp(1, 12);
                let top = cy.saturating_sub(height / 2).min(30 - height);
                let left = cx.saturating_sub(width / 2).min(32 - width);
                for r in top..top + height {
                    let mut spans = vec![Span::raw(format!("{r:02} "))];
                    for c in left..left + width {
                        let value = self.preview[r * 32 + c];
                        if (cx, cy) == (c, r) {
                            spans.push(Span::styled(format!("[{value:02X}]"), FOCUSED_ROW));
                        } else {
                            spans.push(Span::raw(format!(" {value:02X} ")));
                        }
                    }
                    line(
                        frame,
                        body,
                        y + 2 + (r - top) as u16,
                        Line::from(spans),
                        LIST_ROW,
                    );
                }
            }
            AssetKind::PointerTable { .. } => {
                line(
                    frame,
                    body,
                    y + 1,
                    "    #   Source     CPU     Destination",
                    LIST_ROW,
                );
                let list = Rect {
                    y: body.y.saturating_add(y + 2),
                    height: body.height.saturating_sub(y + 2),
                    ..body
                };
                let rows = table_rows(list, self.cursor.index, self.pointers.len());
                for (n, i) in rows.clone().enumerate() {
                    let mapping = self.pointers[i];
                    let text = format!(
                        " {i:>4}   {:08X}   ${:04X}   {}",
                        view.source().offset.get() + i as u64 * 2,
                        mapping.address,
                        destination(mapping)
                    );
                    line(
                        frame,
                        list,
                        n as u16,
                        text,
                        if self.cursor.index == i {
                            FOCUSED_ROW
                        } else {
                            LIST_ROW
                        },
                    );
                }
                return ListFrame::list(surface.close, list, rows);
            }
            AssetKind::Text { .. } => {
                let rows = usize::from(body.height.saturating_sub(y + 1));
                let stride = super::resource_stride(view.kind(), body.width);
                let first = (self.cursor.index / stride)
                    .saturating_sub(rows / 2)
                    .min(self.preview.len().div_ceil(stride).saturating_sub(rows));
                for (n, chunk) in self
                    .preview
                    .chunks(stride)
                    .enumerate()
                    .skip(first)
                    .take(rows)
                {
                    // One visible cell per source byte, even for control and non-UTF-8 data.
                    let mut spans = vec![Span::raw(format!(" {:03X}  ", n * stride))];
                    for (i, &byte) in chunk.iter().enumerate() {
                        let glyph = if byte.is_ascii_graphic() || byte == b' ' {
                            char::from(byte)
                        } else {
                            '.'
                        };
                        let style = if n * stride + i == self.cursor.index {
                            FOCUSED_ROW
                        } else {
                            LIST_ROW
                        };
                        spans.push(Span::styled(glyph.to_string(), style));
                    }
                    line(
                        frame,
                        body,
                        y + 1 + (n - first) as u16,
                        Line::from(spans),
                        LIST_ROW,
                    );
                }
            }
            AssetKind::Palette | AssetKind::RlePairs { .. } => {
                let label = if view.kind() == &AssetKind::Palette {
                    " 32 palette indices, shown as stored".into()
                } else {
                    format!(
                        " RLE pairs   {} decoded bytes   View only",
                        self.preview.len()
                    )
                };
                line(frame, body, y + 1, label, LIST_ROW);
                let rows = usize::from(body.height.saturating_sub(y + 2));
                let decoded = self.decoded_resource();
                let stride = super::resource_stride(view.kind(), body.width);
                let selected = self.cursor.index / stride;
                let first = selected
                    .saturating_sub(rows / 2)
                    .min(self.preview.len().div_ceil(stride).saturating_sub(rows));
                for (n, chunk) in self
                    .preview
                    .chunks(stride)
                    .enumerate()
                    .skip(first)
                    .take(rows)
                {
                    let mut spans = vec![Span::raw(format!(" {:03X} ", n * stride))];
                    for (i, &byte) in chunk.iter().enumerate() {
                        spans.push(Span::raw(" "));
                        let hex = format!("{byte:02X}");
                        spans.push(if !decoded && n * stride + i == self.cursor.index {
                            Span::styled(hex, FOCUSED_ROW)
                        } else {
                            Span::raw(hex)
                        });
                    }
                    let style = if decoded && n == selected {
                        FOCUSED_ROW
                    } else {
                        LIST_ROW
                    };
                    line(
                        frame,
                        body,
                        y + 2 + (n - first) as u16,
                        Line::from(spans),
                        style,
                    );
                }
                if view.kind() == &AssetKind::Palette
                    && body.width >= 60
                    && let Some(profile) = &self.profile
                    && profile.preview_rgb.len() == 64
                {
                    line(
                        frame,
                        body,
                        y + 5,
                        " Preview RGB   /   Stored order",
                        HEADER,
                    );
                    for (n, indices) in self.preview.chunks(16).enumerate() {
                        let top = y + 6 + n as u16 * 3;
                        let mut blocks = vec![Span::raw(format!(" {:03X}  ", n * 16))];
                        let mut numbers = String::from("      ");
                        for (i, &index) in indices.iter().enumerate() {
                            if i > 0 && i % 4 == 0 {
                                blocks.push(Span::raw("  "));
                                numbers.push_str("  ");
                            }
                            let [r, g, b] = profile.preview_rgb[usize::from(index & 63)];
                            blocks.push(Span::styled("   ", Style::new().bg(Color::Rgb(r, g, b))));
                            numbers.push_str(&format!("{index:02X} "));
                        }
                        line(frame, body, top, Line::from(blocks), LIST_ROW);
                        line(frame, body, top + 1, numbers, LIST_ROW);
                    }
                }
            }
        }
        ListFrame::close(surface.close)
    }

    fn background_preview(&self, frame: &mut Frame<'_>, body: Rect, bg: &BackgroundPreview) {
        let cols = (body.width / 8).min(8) as u8;
        let rows = (body.height.saturating_sub(4) / 4).min(3) as u8;
        if cols == 0 || rows == 0 {
            return;
        }
        let x = self.cursor.x;
        let y = self.cursor.y;
        let left = x.saturating_sub(cols / 2).min(32 - cols);
        let top = y.saturating_sub(rows / 2).min(30 - rows);
        let margin = (body.width - u16::from(cols) * 8) / 2;
        line(
            frame,
            body,
            0,
            format!(" Palette    {}   (preview RGB)", bg.spec.palette),
            HEADER,
        );
        let rgb = |[r, g, b]: [u8; 3]| Color::Rgb(r, g, b);
        for r in 0..rows {
            let mut lines: [Vec<Span<'_>>; 4] = std::array::from_fn(|_| Vec::new());
            for c in 0..cols {
                let Some(cell) = NametableCell::read(&self.preview, left + c, top + r) else {
                    return;
                };
                let tile = bg.tile(cell.tile);
                let Some(colors) = bg.swatches(cell) else {
                    return;
                };
                let color = |x, y| rgb(colors[usize::from(tile.pixel(x, y).unwrap_or_default())]);
                for (i, parts) in lines.iter_mut().enumerate() {
                    let py = i as u8 * 2;
                    for px in 0..8 {
                        parts.push(Span::styled(
                            "▀",
                            Style::new().fg(color(px, py)).bg(color(px, py + 1)),
                        ));
                    }
                }
            }
            for (i, parts) in lines.into_iter().enumerate() {
                let mut padded = vec![Span::raw(" ".repeat(usize::from(margin)))];
                padded.extend(parts);
                line(
                    frame,
                    body,
                    2 + u16::from(r) * 4 + i as u16,
                    Line::from(padded),
                    LIST_ROW,
                );
            }
        }
        let marker = u16::from(x - left) * 8 + margin;
        line(
            frame,
            body,
            1,
            format!("{}╭──────╮", " ".repeat(usize::from(marker))),
            LIST_ROW,
        );
        let end = 2 + u16::from(rows) * 4;
        line(
            frame,
            body,
            end,
            format!("{}╰──────╯", " ".repeat(usize::from(marker))),
            LIST_ROW,
        );
        if margin != 0 {
            let selected_y = 2 + u16::from(y - top) * 4;
            for dy in 0..4 {
                let edge = |at| Rect::new(at, body.y + selected_y + dy, 1, 1);
                frame.render_widget(
                    Paragraph::new("│").style(FOCUSED_ROW),
                    edge(body.x + margin - 1),
                );
                frame.render_widget(
                    Paragraph::new("│").style(FOCUSED_ROW),
                    edge(body.x + margin + u16::from(cols) * 8),
                );
            }
        }
        if let Some(cell) = NametableCell::read(&self.preview, x, y) {
            line(
                frame,
                body,
                end + 1,
                format!(
                    " Cell ({x},{y})    Tile {:02X}    CHR {}   Pattern FO {:08X}",
                    cell.tile,
                    bg.spec.chr_bank,
                    bg.pattern_source.get() + u64::from(cell.tile) * 16
                ),
                LIST_ROW,
            );
        }
    }

    fn overlay(&self, frame: &mut Frame<'_>, area: Rect, mut targets: ListFrame) -> ListFrame {
        if let Some(choice) = self.choice {
            let values = header::options(choice.field);
            let surface = centered_table(
                frame,
                area,
                26,
                values.len() as u16 + 4,
                Line::from(format!(" {:?} ", choice.field)).centered(),
                Line::default(),
            );
            let body = surface.content;
            let rows = table_rows(body, usize::from(choice.selected), values.len());
            targets = ListFrame::list(surface.close, body, rows.clone());
            for (row, i) in rows.enumerate() {
                line(
                    frame,
                    body,
                    row as u16,
                    values[i],
                    if i == usize::from(choice.selected) {
                        FOCUSED_ROW
                    } else {
                        LIST_ROW
                    },
                );
            }
        } else if let Some((kind, input)) = &self.input {
            let (title, label, width) = match kind {
                Input::Profile => (
                    " Asset profile ".to_owned(),
                    "JSON file name".to_owned(),
                    72,
                ),
                Input::Store => (
                    if self.decoded_resource() {
                        " Store decoded bytes "
                    } else {
                        " Store resource "
                    }
                    .into(),
                    String::new(),
                    70,
                ),
                Input::Header(field) => (format!(" {field:?} "), "Value".into(), 76),
                Input::AssetByte => {
                    let offset = self.source_byte(false).map_or(0, |f| f.get());
                    (" Resource byte ".to_owned(), format!("{offset:08X}"), 36)
                }
            };
            let surface =
                dimmed_dialog_layout(frame, area, width, 5, Line::from(title).centered(), PANEL);
            targets = ListFrame::close(surface.close);
            let body = surface.content.inner(Margin::new(1, 0));
            let skip = if label.is_empty() {
                0
            } else {
                (label.len() as u16 + 2).min(body.width.saturating_sub(2))
            };
            if skip > 0 {
                line(frame, body, 0, format!("{label}:"), PANEL);
            }
            let field = Rect::new(
                body.x + skip,
                body.y,
                body.width.saturating_sub(skip),
                body.height.min(1),
            );
            if !field.is_empty() {
                input.render(
                    frame,
                    field,
                    self.help.is_none() && self.alert.is_none(),
                    true,
                );
            }
        } else if let Some(pending) = &self.pending {
            let (label, changes) = match pending {
                Pending::Tile(e) => {
                    let r = usize::from(e.y());
                    let plane = |i| {
                        format!(
                            "{:08X}  {:02X} -> {:02X}",
                            e.offset().get() + i as u64,
                            e.before().planes[i],
                            e.after().planes[i]
                        )
                    };
                    (
                        format!(
                            " Review pixel ({},{}): {} -> {}",
                            e.x(),
                            e.y(),
                            e.before().pixel(e.x(), e.y()).unwrap_or_default(),
                            e.after().pixel(e.x(), e.y()).unwrap_or_default()
                        ),
                        format!(" L {}    H {}", plane(r), plane(r + 8)),
                    )
                }
                Pending::Header(e) => (
                    format!(
                        " Review {:?} FO {:X}: {:02X} -> {:02X}",
                        e.field(),
                        e.offset().get(),
                        e.before(),
                        e.after()
                    ),
                    " One header byte. Section sizes stay unchanged".into(),
                ),
                Pending::Asset(e) => (
                    format!(
                        " Review asset FO {:08X}: {:02X} -> {:02X}",
                        e.offset().get(),
                        e.before(),
                        e.after()
                    ),
                    format!(
                        " {}",
                        self.resources
                            .get(self.selected)
                            .map_or("", AssetView::name)
                    ),
                ),
            };
            let surface = dimmed_dialog_layout(frame, area, 64, 6, "", PANEL);
            targets = ListFrame::close(surface.close);
            let body = surface.content;
            line(frame, body, 0, label, PANEL);
            line(frame, body, 1, changes, PANEL);
        }
        if let Some(error) = &self.alert {
            if error.chars().count() <= 42 && area.width >= 48 {
                return ListFrame::close(render_compact_alert(frame, area, error));
            } else {
                let surface = dimmed_dialog_layout(frame, area, 74, 7, "", ERROR_PANEL);
                targets = ListFrame::close(surface.close);
                let body = surface.content;
                frame.render_widget(
                    Paragraph::new(error.as_str())
                        .centered()
                        .style(ERROR_PANEL)
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    body,
                );
            }
        } else if !self.message.is_empty() {
            let bar = area.height.saturating_sub(2);
            let width = (self.message.chars().count() as u16)
                .saturating_add(2)
                .min(area.width);
            let prompt = Rect::new(
                area.x + (area.width - width) / 2,
                area.y,
                width,
                area.height.saturating_sub(1),
            );
            line(
                frame,
                prompt,
                bar,
                format!(" {} ", self.message),
                FOCUSED_ROW,
            );
        }
        targets
    }
}
