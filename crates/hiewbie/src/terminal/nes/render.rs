//! Use the same inset dialogs, header columns and selection colors as F8.

use hiewbie_core::formats::nes::{MappingStatus, Version};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::super::modal_keys::Bar;
use super::super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface, dialog_surface_with_dimmed_shadow,
    render_header_columns_with_widths, row,
};
use super::{
    AddressDomain, AssetKind, AssetView, BackgroundPreview, BankContext, Cartridge, Input,
    KeyModifiers, MapperProfile, Mapping, NametableCell, Page, Panel, Pending, Tile, modal_keys,
};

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
            "FO {:08X}   PRG {}  {}",
            file.get(),
            number(mapping.bank),
            status(mapping)
        ),
        None => status(mapping).into(),
    }
}

fn vectors(frame: &mut Frame<'_>, body: Rect, y: u16, cart: &Cartridge, context: BankContext) {
    line(
        frame,
        body,
        y,
        "   Vector          Source     CPU     Destination",
        HEADER,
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
            format!(" {} {name:<8}      {details}", i + 1),
            PANEL,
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
) {
    let title = format!(" {} cartridge  {} ", cart.version.label(), board(cart));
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
    let height = 16 + count + if notes.is_empty() { 0 } else { 2 };
    let body = dialog_surface_with_dimmed_shadow(frame, area, 76, height, title, PANEL);
    let mut mapper = number(cart.mapper);
    if let Some(sub) = cart.submapper {
        mapper.push_str(&format!(" / {sub}"));
    }
    let columns = [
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
    let wide = body.width >= 64;
    let first = if wide { 5 } else { 10 };
    render_header_columns_with_widths(
        frame,
        Rect {
            height: body.height.min(first),
            ..body
        },
        columns,
        29,
        30,
    );
    line(
        frame,
        body,
        first,
        " Section      File offset        Declared       Available  (bytes)",
        HEADER,
    );
    let mut y = first + 1;
    for (name, span) in sections {
        if let Some(span) = span {
            line(
                frame,
                body,
                y,
                format!(
                    " {name:<12} {:08X}  {:>16} {:>15}  {}",
                    span.start,
                    span.declared,
                    span.available,
                    if span.complete() { "" } else { "short" }
                ),
                PANEL,
            );
            y += 1;
        }
    }
    vectors(frame, body, y, cart, context);
    y += 4;
    if notes.is_empty() {
        let hint = if cart.profile == MapperProfile::Unqualified {
            " F6  Physical banks     F4  Header bytes"
        } else {
            " F5  Reset in Code     F6  Banks     F7  CHR tiles     F9  Assets"
        };
        line(frame, body, y + 1, hint, PANEL);
    } else {
        let index = selected.min(notes.len() - 1);
        let lines = Rect {
            x: body.x.saturating_add(1),
            y: body.y.saturating_add(y),
            width: body.width.saturating_sub(2),
            height: body.height.saturating_sub(y).min(2),
        };
        if lines.height > 0 && lines.width > 0 {
            frame.render_widget(
                Paragraph::new(notes[index].as_str())
                    .style(FOCUSED_ROW)
                    .wrap(ratatui::widgets::Wrap { trim: true }),
                lines,
            );
        }
        let hint = if notes.len() > 1 {
            format!(
                " Up/Down  Note {}/{}     F2  Structures     F4  Header bytes",
                index + 1,
                notes.len()
            )
        } else {
            " F2  Structure records     F4  Header bytes".into()
        };
        line(frame, body, y + 2, hint, PANEL);
    }
}

fn table_rows(body: Rect, selected: usize, count: usize) -> std::ops::Range<usize> {
    let n = usize::from(body.height.saturating_sub(2));
    let first = selected.saturating_sub(n / 2).min(count.saturating_sub(n));
    first..(first + n).min(count)
}

pub(in crate::terminal) fn render_fields(
    frame: &mut Frame<'_>,
    area: Rect,
    cart: &Cartridge,
    selected: usize,
) {
    let title = format!(" {} header bytes ", cart.version.label());
    let body = dialog_surface_with_dimmed_shadow(frame, area, 68, 22, title, PANEL);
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
    line(
        frame,
        body,
        0,
        " File offset   Hex   Bits       Field",
        HEADER,
    );
    for (row, i) in table_rows(body, selected, cart.header.len()).enumerate() {
        let value = cart.header[i];
        let name = if i < 8 { common[i] } else { tail[i - 8] };
        line(
            frame,
            body,
            row as u16 + 1,
            format!(" {i:08X}       {value:02X}   {value:08b}   {name}"),
            if selected == i { FOCUSED_ROW } else { PANEL },
        );
    }
    line(
        frame,
        body,
        body.height.saturating_sub(1),
        " Enter  Open byte in Hex     F3  Review edit     Esc  Header",
        HEADER,
    );
}

pub(in crate::terminal) fn render_structures(
    frame: &mut Frame<'_>,
    area: Rect,
    cart: &Cartridge,
    context: BankContext,
    records: &[super::StructureRecord],
    selected: usize,
) {
    let height = 6 + records.len().min(17) as u16;
    let body =
        dialog_surface_with_dimmed_shadow(frame, area, 74, height, " NES structures ", PANEL);
    line(
        frame,
        body,
        0,
        " Record                     Source       Target       Bytes",
        HEADER,
    );
    for (row, i) in table_rows(body, selected, records.len()).enumerate() {
        let record = &records[i];
        let target = super::structure_target(cart, context, record);
        let text = target.map_or_else(
            || "unavailable".into(),
            |span| format!("{:08X}     {}", span.offset.get(), span.len),
        );
        line(
            frame,
            body,
            row as u16 + 1,
            format!(
                " {:<26} {:08X}     {text}",
                record.name,
                record.record.offset.get()
            ),
            if i == selected { FOCUSED_ROW } else { PANEL },
        );
    }
    line(
        frame,
        body,
        body.height.saturating_sub(1),
        " Enter  Follow target in Hex     R  Source bytes     Esc  Header",
        HEADER,
    );
}

impl Panel {
    pub(in crate::terminal) fn render_functions(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        modifiers: KeyModifiers,
    ) {
        modal_keys::render_layer(frame, area, &self.functions(), Bar::TwelveSlots, modifiers);
    }

    pub(in crate::terminal) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let (width, height, title) = match self.page {
            Page::Banks => (
                76,
                15 + self.bank_count().clamp(1, 7) as u16,
                " NES cartridge / banks ",
            ),
            Page::Tiles => (72, 21, " NES CHR tiles "),
            Page::Resources => (76, 23, " NES assets "),
        };
        let body = dialog_surface(frame, area, width, height, title, PANEL);
        let footer = if self.pending.is_some() || self.input.is_some() {
            3
        } else {
            1
        };
        let content = Rect {
            height: body.height.saturating_sub(footer),
            ..body
        };
        match self.page {
            Page::Banks => self.banks(frame, content),
            Page::Tiles => self.tiles(frame, content),
            Page::Resources => self.assets(frame, content),
        }
        self.footer(frame, body, content.height);
    }

    fn banks(&self, frame: &mut Frame<'_>, body: Rect) {
        let cart = &self.cartridge;
        let prg = self.bank_domain == AddressDomain::PrgBank;
        let bank_type = if prg { "PRG" } else { "CHR" };
        line(
            frame,
            body,
            0,
            format!(
                " {}   {}    Mapper {}    Left/Right  PRG or CHR",
                cart.version.label(),
                board(cart),
                number(cart.mapper)
            ),
            PANEL,
        );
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
                i as u16 + 1,
                format!(
                    " {label}   {kind} {:>4}    {:<12}  {at}",
                    number(mapping.bank),
                    status(mapping)
                ),
                PANEL,
            );
        }
        line(
            frame,
            body,
            4,
            format!(" {bank_type} bank      File offset     Bytes       Inspection window"),
            HEADER,
        );
        let count = self.bank_count();
        let visible = u64::from(body.height.saturating_sub(10).min(7));
        let first = self
            .bank
            .saturating_sub(visible / 2)
            .min(count.saturating_sub(visible));
        if count == 0 {
            line(
                frame,
                body,
                5,
                format!(" No physical {bank_type}-ROM banks"),
                PANEL,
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
                    " {bank:>7}      {:08X}    {:>7}       {windows}",
                    range.offset.get(),
                    range.len
                )
            } else {
                format!(" {bank:>7}      incomplete")
            };
            line(
                frame,
                body,
                5 + i as u16,
                text,
                if self.bank == bank {
                    FOCUSED_ROW
                } else {
                    PANEL
                },
            );
        }
        let y = 6 + visible.min(count.max(1)) as u16;
        vectors(frame, body, y, cart, self.context);
        let hint = match cart.profile {
            MapperProfile::Uxrom => " P  Next PRG bank     Enter  Select     G  Physical bytes",
            MapperProfile::Cnrom => " C  Next CHR bank     Enter  Open       G  Physical bytes",
            _ => " G  Physical bytes      1/2/3  Vector in Code      Tab  Next page",
        };
        line(frame, body, y + 4, hint, PANEL);
    }

    fn tiles(&self, frame: &mut Frame<'_>, body: Rect) {
        let Some((offset, original)) = self.tile_cache else {
            let reason = if self.chr_bank.is_none() {
                " C  Select a CNROM CHR bank first"
            } else if self.cartridge.chr.declared == 0 {
                " No CHR-ROM. RAM has no tile bytes in the file"
            } else {
                " CHR-ROM bytes are incomplete"
            };
            line(frame, body, 0, reason, PANEL);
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
            PANEL,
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
                    cells.push(Span::styled("  ", PANEL.bg(Color::Rgb(r, g, b))));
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
                if y == self.y { HEADER } else { PANEL },
            ));
            line(frame, body, u16::from(y) + 2, Line::from(cells), PANEL);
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
                PANEL,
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
        line(frame, body, 12, provenance, PANEL);
        line(
            frame,
            body,
            13,
            " [ ]  Tile     Arrows  Pixel     0..3  Paint     L/H  Plane",
            PANEL,
        );
    }

    fn assets(&self, frame: &mut Frame<'_>, body: Rect) {
        let Some(profile) = &self.profile else {
            line(frame, body, 0, " No asset profile selected", PANEL);
            line(
                frame,
                body,
                2,
                " L  Load a JSON profile for this cartridge",
                HEADER,
            );
            return;
        };
        line(
            frame,
            body,
            0,
            format!(
                " {}   v{}   {} assets",
                profile.name,
                profile.version,
                self.resources.len()
            ),
            PANEL,
        );
        let Some(view) = self.resources.get(self.selected) else {
            return;
        };
        if self.cursor.graphic
            && let Some(bg) = &self.background
        {
            self.background_preview(frame, body, bg);
            return;
        }
        let visible = if self.cursor.focused {
            1
        } else {
            self.resources.len().min(4)
        };
        let start = self
            .selected
            .saturating_sub(visible / 2)
            .min(self.resources.len().saturating_sub(visible));
        for (i, resource) in self.resources.iter().enumerate().skip(start).take(visible) {
            line(
                frame,
                body,
                1 + (i - start) as u16,
                format!(
                    " {:08X}   {:4}   {} | {}",
                    resource.source().offset.get(),
                    resource.source().len,
                    resource.name(),
                    resource.kind().label()
                ),
                if i == self.selected {
                    FOCUSED_ROW
                } else {
                    PANEL
                },
            );
        }
        let y = visible as u16 + 1;
        line(
            frame,
            body,
            y,
            format!(
                " PRG bank {}   FO {:08X}   {} bytes    Asset {}/{}",
                view.bank(),
                view.source().offset.get(),
                view.source().len,
                self.selected + 1,
                self.resources.len()
            ),
            HEADER,
        );
        if self.preview.is_empty() {
            return;
        }
        match view.kind() {
            AssetKind::Nametable => {
                let (cx, cy) = (usize::from(self.cursor.x), usize::from(self.cursor.y));
                let index = cy * 32 + cx;
                let attr = 960 + (cy / 4) * 8 + cx / 4;
                let Some(cell) = NametableCell::read(&self.preview, self.cursor.x, self.cursor.y)
                else {
                    return;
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
                    PANEL,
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
                        PANEL,
                    );
                }
            }
            AssetKind::PointerTable { .. } => {
                line(
                    frame,
                    body,
                    y + 1,
                    "    #   Source     CPU     Destination",
                    PANEL,
                );
                let rows = usize::from(body.height.saturating_sub(y + 2));
                let first = self
                    .cursor
                    .index
                    .saturating_sub(rows / 2)
                    .min(self.pointers.len().saturating_sub(rows));
                for (i, &mapping) in self.pointers.iter().enumerate().skip(first).take(rows) {
                    let text = format!(
                        " {i:>4}   {:08X}   ${:04X}   {}",
                        view.source().offset.get() + i as u64 * 2,
                        mapping.address,
                        destination(mapping)
                    );
                    line(
                        frame,
                        body,
                        y + 2 + (i - first) as u16,
                        text,
                        if self.cursor.focused && self.cursor.index == i {
                            FOCUSED_ROW
                        } else {
                            PANEL
                        },
                    );
                }
            }
            AssetKind::Text { .. } => {
                let rows = usize::from(body.height.saturating_sub(y + 1));
                let first = self
                    .cursor
                    .index
                    .saturating_sub(rows / 2)
                    .min(self.preview.len().div_ceil(60).saturating_sub(rows));
                for (n, chunk) in self.preview.chunks(60).enumerate().skip(first).take(rows) {
                    line(
                        frame,
                        body,
                        y + 1 + (n - first) as u16,
                        format!(
                            " {:03X}  {}",
                            n * 60,
                            super::super::escaped_text(&String::from_utf8_lossy(chunk))
                        ),
                        if self.cursor.focused && n == self.cursor.index {
                            FOCUSED_ROW
                        } else {
                            PANEL
                        },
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
                line(frame, body, y + 1, label, PANEL);
                let rows = usize::from(body.height.saturating_sub(y + 2));
                let first = self
                    .cursor
                    .index
                    .saturating_sub(rows / 2)
                    .min(self.preview.len().div_ceil(16).saturating_sub(rows));
                for (n, chunk) in self.preview.chunks(16).enumerate().skip(first).take(rows) {
                    let hex = chunk
                        .iter()
                        .map(|b| format!("{b:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    line(
                        frame,
                        body,
                        y + 2 + (n - first) as u16,
                        format!(" {:03X}  {hex}", n * 16),
                        if self.cursor.focused && n == self.cursor.index {
                            FOCUSED_ROW
                        } else {
                            PANEL
                        },
                    );
                }
                if view.kind() == &AssetKind::Palette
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
                        line(frame, body, top, Line::from(blocks), PANEL);
                        line(frame, body, top + 1, numbers, PANEL);
                    }
                }
            }
        }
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
            format!(
                " {}     {}   (preview RGB)",
                bg.spec.nametable, bg.spec.palette
            ),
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
                    PANEL,
                );
            }
        }
        let marker = u16::from(x - left) * 8 + margin;
        line(
            frame,
            body,
            1,
            format!("{}╭──────╮", " ".repeat(usize::from(marker))),
            PANEL,
        );
        let end = 2 + u16::from(rows) * 4;
        line(
            frame,
            body,
            end,
            format!("{}╰──────╯", " ".repeat(usize::from(marker))),
            PANEL,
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
                PANEL,
            );
        }
    }

    fn footer(&self, frame: &mut Frame<'_>, body: Rect, y: u16) {
        if let Some((kind, input)) = &self.input {
            let hint = match kind {
                Input::Profile => " Asset profile   JSON file name",
                Input::SaveDecoded => " New file for decoded bytes",
                Input::Header if self.cartridge.version == Version::Nes2 => {
                    " Mirroring M=0/1    Battery B=0/1    Timing T=0..3"
                }
                Input::Header => " Mirroring M=0/1    Battery B=0/1",
                Input::AssetByte => " Resource byte    Decimal index=HH    Example  1=41",
            };
            line(frame, body, y, hint, PANEL);
            if y + 1 < body.height {
                input.render(frame, row(body, y + 1), true, false);
            }
            line(
                frame,
                body,
                y + 2,
                if self.message.is_empty() {
                    " Enter  Accept     Esc  Cancel"
                } else {
                    &self.message
                },
                PANEL,
            );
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
            line(frame, body, y, label, HEADER);
            line(frame, body, y + 1, changes, PANEL);
            line(
                frame,
                body,
                y + 2,
                " Enter  Stage change      Esc  Cancel",
                PANEL,
            );
        } else if !self.message.is_empty() {
            line(frame, body, y, self.message.as_str(), FOCUSED_ROW);
        } else {
            let hint = match self.page {
                Page::Banks => " F2  Mark bank     F4  Bytes     F8  Header     Esc  Close",
                Page::Tiles => " F2  Mark tile     G  Bytes      PgUp/PgDn  Skip 8 tiles",
                Page::Resources if self.decoded_resource() => {
                    " Enter  Inspect     F2  Mark source     F3  Save decoded bytes"
                }
                Page::Resources
                    if self.cursor.focused
                        && self
                            .resources
                            .get(self.selected)
                            .is_some_and(|v| matches!(v.kind(), AssetKind::Text { .. })) =>
                {
                    " Up/Down  Row     G  Source bytes     Esc  List"
                }
                Page::Resources if self.background.is_some() && self.cursor.focused => {
                    " Space  Map/IDs     F7  Tile     A  Attribute     Esc  List"
                }
                Page::Resources if self.cursor.focused && self.pointers.is_empty() => {
                    " Arrows  Cell     G  Tile ID     A  Attribute     Esc  List"
                }
                Page::Resources if self.cursor.focused => {
                    " Up/Down  Pointer    Enter  Target    G  Source    Esc  List"
                }
                Page::Resources => " L  Load     Up/Down  Asset     Enter  Inspect     G  Bytes",
            };
            line(frame, body, y, hint, HEADER);
        }
    }
}
