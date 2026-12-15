//! Keyboard-driven NES cartridge inspection and reviewed pixel/resource edits.

use std::fs::File;
use std::io::Read;

use hiewbie_core::formats::nes::{
    AssetByteEdit, AssetKind, AssetProfile, AssetView, BankContext, Cartridge, CpuRow, HeaderEdit,
    HeaderEditField, MapperProfile, Tile, TileEdit, Vector,
};
use hiewbie_core::{ByteSource, DocumentRevision, Editor};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::render::{PANEL, dialog_surface};
use super::{Command, Dialog, KeyCode, KeyEvent, Ui};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    Summary,
    Tiles,
    Resources,
    Code,
}

enum Input {
    Profile(String),
    AssetByte(String),
    Header(String),
}
enum Pending {
    Tile(TileEdit),
    Asset(AssetByteEdit),
    Header(HeaderEdit),
}

pub(super) struct Panel {
    revision: DocumentRevision,
    cartridge: Cartridge,
    context: BankContext,
    vectors: Option<[Vector; 3]>,
    page: Page,
    tile: u64,
    tile_cache: Option<Tile>,
    x: u8,
    y: u8,
    profile: Option<AssetProfile>,
    resources: Vec<AssetView>,
    selected: usize,
    resource_focus: bool,
    resource_x: u8,
    resource_y: u8,
    resource_preview: Vec<String>,
    code_start: u16,
    code_selected: usize,
    code_rows: Vec<CpuRow>,
    code_history: Vec<u16>,
    code_scroll_history: Vec<u16>,
    input: Option<Input>,
    pending: Option<Pending>,
    message: String,
}

impl Panel {
    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.input.as_ref().map(|_| 512)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        let Some(input) = &mut self.input else { return };
        match data {
            Ok(text) if text.len() <= 512 && !text.chars().any(char::is_control) => {
                let value = match input {
                    Input::Profile(value) | Input::AssetByte(value) | Input::Header(value) => value,
                };
                if value.len() + text.len() <= 512 {
                    value.push_str(text);
                } else {
                    self.message = "NES input exceeds 512 bytes".into();
                }
            }
            Ok(_) => {
                self.message = "NES paste contains control characters or exceeds 512 bytes".into()
            }
            Err(error) => self.message = error.into(),
        }
    }

    fn new<S: ByteSource>(editor: &mut Editor<S>) -> Result<Self, String> {
        editor.refresh_analysis();
        let cartridge = editor
            .executable()
            .and_then(|image| image.nes.clone())
            .ok_or("No current NES cartridge")?;
        let revision = editor
            .document()
            .revision()
            .map_err(|error| error.to_string())?;
        let vectors = cartridge
            .vectors(editor.document_mut(), BankContext::default())
            .map_err(|error| error.to_string())?;
        Ok(Self {
            revision,
            cartridge,
            context: BankContext::default(),
            vectors,
            page: Page::Summary,
            tile: 0,
            tile_cache: None,
            x: 0,
            y: 0,
            profile: None,
            resources: Vec::new(),
            selected: 0,
            resource_focus: false,
            resource_x: 0,
            resource_y: 0,
            resource_preview: Vec::new(),
            code_start: 0,
            code_selected: 0,
            code_rows: Vec::new(),
            code_history: Vec::new(),
            code_scroll_history: Vec::new(),
            input: None,
            pending: None,
            message: "Tab: page  P/C: select mapper bank  Esc: close".into(),
        })
    }

    fn is_current<S: ByteSource>(&self, editor: &Editor<S>) -> bool {
        self.revision.matches(editor.document())
    }

    fn tile_bank(&self) -> Option<u64> {
        if self.cartridge.profile == MapperProfile::Cnrom && self.cartridge.chr_bank_count() > 1 {
            self.context.chr
        } else {
            Some(0)
        }
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let title = match self.page {
            Page::Summary => " NES cartridge / banks ",
            Page::Tiles => " NES CHR tiles ",
            Page::Resources => " NES declared resources ",
            Page::Code => " NES 2A03 disassembly ",
        };
        let content = dialog_surface(frame, area, 88, 27, title, PANEL);
        let mut lines: Vec<Line<'static>> = Vec::new();
        lines.push(Line::from(format!(
            "{} | mapper {:?} | {}",
            self.cartridge.version.label(),
            self.cartridge.mapper,
            self.cartridge.profile.label()
        )));
        lines.push(Line::from(format!(
            "PRG FO {:X}: {} / {} bytes; CHR FO {:X}: {} / {} bytes",
            self.cartridge.prg.start,
            self.cartridge.prg.available,
            self.cartridge.prg.declared,
            self.cartridge.chr.start,
            self.cartridge.chr.available,
            self.cartridge.chr.declared
        )));
        lines.push(Line::from(format!(
            "Selected PRG {:?}; CHR {:?}; runtime bank unknown",
            self.context.prg, self.context.chr
        )));
        lines.push(Line::from(""));
        match self.page {
            Page::Summary => {
                lines.push(Line::from(format!(
                    "Console {}; timing {}; mirroring {}; battery {}",
                    self.cartridge.console_label(),
                    self.cartridge.timing_label(),
                    self.cartridge.mirroring.label(),
                    self.cartridge.battery,
                )));
                lines.push(Line::from(format!(
                    "RAM: PRG {:?} NVRAM {:?}; CHR {:?} NVRAM {:?}",
                    self.cartridge.prg_ram,
                    self.cartridge.prg_nvram,
                    self.cartridge.chr_ram,
                    self.cartridge.chr_nvram
                )));
                if let Some(trainer) = self.cartridge.trainer {
                    lines.push(Line::from(format!(
                        "Trainer FO {:X}: {} / {} bytes",
                        trainer.start, trainer.available, trainer.declared
                    )));
                }
                if let Some(trailing) = self.cartridge.trailing {
                    lines.push(Line::from(format!(
                        "Opaque trailing FO {:X}: {} bytes",
                        trailing.start, trailing.available
                    )));
                }
                for address in [0x8000, 0xC000] {
                    let mapping = self.cartridge.cpu(self.context, address);
                    lines.push(Line::from(format!(
                        "CPU ${address:04X}: {:?} bank {:?} -> {}",
                        mapping.status,
                        mapping.bank,
                        mapping.file.map_or_else(
                            || "unresolved".into(),
                            |file| format!("FO {:X}", file.get())
                        )
                    )));
                }
                if let Some(vectors) = self.vectors {
                    for (index, vector) in vectors.into_iter().enumerate() {
                        lines.push(Line::from(format!(
                            "{} {} vector FO {:X}: CPU ${:04X} -> {}",
                            index + 1,
                            vector.name,
                            vector.source.get(),
                            vector.address,
                            vector.target.file.map_or_else(
                                || format!("{:?}", vector.target.status),
                                |file| format!("FO {:X} ({:?})", file.get(), vector.target.status)
                            )
                        )));
                    }
                } else {
                    lines.push(Line::from("NMI/reset/IRQ vectors unavailable"));
                }
                let mapping = self.cartridge.ppu(self.context, 0);
                lines.push(Line::from(format!(
                    "PPU $0000: {:?} bank {:?} -> {}",
                    mapping.status,
                    mapping.bank,
                    mapping.file.map_or_else(
                        || "unresolved".into(),
                        |file| format!("FO {:X}", file.get())
                    )
                )));
                lines.push(Line::from("P: next UxROM PRG bank  C: next CNROM CHR bank"));
                lines.push(Line::from(
                    "E: review M=0/1 mirroring, B=0/1 battery, T=0..3 timing",
                ));
                lines.push(Line::from(
                    "D: disassemble reset  T: tiles  R: resources  G: bank  1/2/3: vector",
                ));
            }
            Page::Tiles => {
                lines.push(Line::from(format!(
                    "Physical CHR bank {:?}, tile {} (0..511), pixel ({},{})",
                    self.tile_bank(),
                    self.tile,
                    self.x,
                    self.y
                )));
                lines.push(Line::from(
                    "[ / ]: tile  arrows: pixel  0..3: preview color  Enter: apply",
                ));
                lines.push(Line::from("Color indices only; no palette inferred"));
                if let Some(bank) = self.tile_bank() {
                    let offset = self
                        .cartridge
                        .bank_range(hiewbie_core::formats::nes::AddressDomain::ChrBank, bank)
                        .and_then(|range| range.offset.get().checked_add(self.tile * 16));
                    lines.push(Line::from(format!(
                        "Source: {}",
                        offset.map_or_else(
                            || "unavailable".into(),
                            |value| format!("FO {value:X}+10")
                        )
                    )));
                } else {
                    lines.push(Line::from("Select a CNROM bank with C"));
                }
                let tile = match &self.pending {
                    Some(Pending::Tile(edit)) => Some(edit.after),
                    _ => self.cached_tile(),
                };
                if let Some(tile) = tile {
                    for y in 0..8 {
                        let mut row = Vec::new();
                        for x in 0..8 {
                            let pixel = tile.pixel(x, y).unwrap_or(0);
                            let text = if x == self.x && y == self.y {
                                format!("[{pixel}]")
                            } else {
                                format!(" {pixel} ")
                            };
                            let style = self
                                .profile
                                .as_ref()
                                .and_then(|profile| profile.preview_palette)
                                .map_or(Style::default(), |colors| {
                                    let rgb = colors[usize::from(pixel)];
                                    Style::default().fg(Color::Rgb(rgb[0], rgb[1], rgb[2]))
                                });
                            row.push(Span::styled(text, style));
                        }
                        lines.push(Line::from(row));
                    }
                    lines.push(Line::from(format!(
                        "Bitplanes: {}",
                        tile.planes
                            .iter()
                            .map(|byte| format!("{byte:02X}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )));
                } else {
                    lines.push(Line::from("CHR tile unavailable or bank incomplete"));
                }
            }
            Page::Resources => {
                lines.push(Line::from(
                    "L: load profile  Up/Down: select  Enter: map focus  G: raw bytes",
                ));
                lines.push(Line::from("E: review one byte replacement as index=HH"));
                if let Some(profile) = &self.profile {
                    lines.push(Line::from(format!(
                        "Profile: {}{}",
                        super::escaped_text(&profile.name),
                        if self.resource_focus {
                            " [map focus]"
                        } else {
                            ""
                        }
                    )));
                    let start = self.selected.saturating_sub(1);
                    for (index, view) in self.resources.iter().enumerate().skip(start).take(3) {
                        lines.push(Line::from(format!(
                            "{} {} | {} | PRG {} | FO {:X}+{:X}",
                            if index == self.selected { '>' } else { ' ' },
                            super::escaped_text(&view.name),
                            view.kind.label(),
                            view.bank,
                            view.offset.get(),
                            view.len
                        )));
                    }
                    for detail in self.resource_preview.iter().take(9) {
                        lines.push(Line::from(detail.clone()));
                    }
                } else {
                    lines.push(Line::from(
                        "No profile loaded. No resource directory is inferred.",
                    ));
                }
            }
            Page::Code => {
                lines.push(Line::from(
                    "Linear 2A03 decode from selected CPU address; data is not inferred",
                ));
                lines.push(Line::from(
                    "Arrows: select  Enter: follow direct branch  Backspace: return",
                ));
                for (index, row) in self.code_rows.iter().enumerate() {
                    let instruction = &row.instruction;
                    let bytes = instruction
                        .bytes()
                        .iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let target = row.target.map_or_else(String::new, |target| {
                        target.file.map_or_else(
                            || format!("  -> {:?}", target.status),
                            |file| format!("  -> FO {:X} ({:?})", file.get(), target.status),
                        )
                    });
                    let text = format!(
                        "{} ${:04X}  FO {:05X}  {:<8} {:<20}{}",
                        if index == self.code_selected {
                            '>'
                        } else {
                            ' '
                        },
                        instruction.address,
                        row.source.get(),
                        bytes,
                        instruction.text,
                        target,
                    );
                    let style = if index == self.code_selected {
                        Style::default().fg(Color::Black).bg(Color::Yellow)
                    } else {
                        Style::default()
                    };
                    lines.push(Line::from(Span::styled(text, style)));
                }
                if self.code_rows.is_empty() {
                    lines.push(Line::from(
                        "No uniquely file-backed PRG instruction at this CPU address",
                    ));
                }
                lines.push(Line::from(
                    "1/2/3: NMI/reset/IRQ  G: raw source  P: PRG bank",
                ));
            }
        }
        if let Some(input) = &self.input {
            let (label, value) = match input {
                Input::Profile(value) => ("Profile path", value),
                Input::AssetByte(value) => ("Byte index=HH", value),
                Input::Header(value) => ("Header field=value", value),
            };
            lines.push(Line::from(format!("{label}: {value}_")));
        }
        if let Some(pending) = &self.pending {
            match pending {
                Pending::Tile(edit) => lines.push(Line::from(format!(
                    "Review pixel ({},{}): {} -> {} at FO {:X}; Enter commits, Esc cancels",
                    edit.x,
                    edit.y,
                    edit.before.pixel(edit.x, edit.y).unwrap_or(0),
                    edit.after.pixel(edit.x, edit.y).unwrap_or(0),
                    edit.offset.get()
                ))),
                Pending::Asset(edit) => lines.push(Line::from(format!(
                    "Review byte FO {:X}: {:02X} -> {:02X}; Enter commits, Esc cancels",
                    edit.offset.get(),
                    edit.before,
                    edit.after
                ))),
                Pending::Header(edit) => lines.push(Line::from(format!(
                    "Review {:?} FO {:X}: {:02X} -> {:02X}; Enter commits, Esc cancels",
                    edit.field,
                    edit.offset.get(),
                    edit.before,
                    edit.after
                ))),
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(self.message.clone()));
        frame.render_widget(Paragraph::new(lines).style(PANEL), content);
    }

    // Render uses a cached tile snapshot. Key handling refreshes it on tile/bank
    // changes; the document revision gate prevents silently showing stale data.
    fn cached_tile(&self) -> Option<Tile> {
        self.tile_cache
    }

    fn reload_tile<S: ByteSource>(&mut self, editor: &mut Editor<S>) {
        self.tile_cache = self
            .tile_bank()
            .and_then(|bank| {
                Tile::read(editor.document_mut(), &self.cartridge, bank, self.tile).ok()
            })
            .map(|(_, tile)| tile);
    }

    fn reload_vectors<S: ByteSource>(&mut self, editor: &mut Editor<S>) {
        self.vectors = self
            .cartridge
            .vectors(editor.document_mut(), self.context)
            .ok()
            .flatten();
    }

    fn reload_code<S: ByteSource>(&mut self, editor: &mut Editor<S>) {
        match self
            .cartridge
            .cpu_rows(editor.document_mut(), self.context, self.code_start, 10)
        {
            Ok(rows) => {
                self.code_rows = rows;
                self.code_selected = self
                    .code_selected
                    .min(self.code_rows.len().saturating_sub(1));
            }
            Err(error) => {
                self.code_rows.clear();
                self.message = error.to_string();
            }
        }
    }

    fn reload_resource<S: ByteSource>(&mut self, editor: &mut Editor<S>) {
        self.resource_preview.clear();
        let Some(view) = self.resources.get(self.selected) else {
            return;
        };
        let bytes = match view.read(editor.document_mut()) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.resource_preview.push(error.to_string());
                return;
            }
        };
        match view.kind {
            AssetKind::Nametable => {
                let x = usize::from(self.resource_x);
                let y = usize::from(self.resource_y);
                let attribute_index = 960 + (y / 4) * 8 + x / 4;
                let attribute = bytes[attribute_index];
                let shift = ((y % 4) / 2) * 4 + ((x % 4) / 2) * 2;
                self.resource_preview.push(format!(
                    "Cell ({x},{y}): tile {:02X}, palette {} | tile FO {:X}, attribute FO {:X}",
                    bytes[y * 32 + x],
                    (attribute >> shift) & 3,
                    view.offset.get() + (y * 32 + x) as u64,
                    view.offset.get() + attribute_index as u64,
                ));
                self.resource_preview
                    .push("Enter: focus map; arrows: move cell; Esc: list".into());
                let start_y = y.saturating_sub(3).min(22);
                let start_x = x.saturating_sub(7).min(16);
                for row in start_y..start_y + 8 {
                    let mut line = format!("{row:02} ");
                    for column in start_x..start_x + 16 {
                        if row == y && column == x {
                            line.push_str(&format!("[{:02X}]", bytes[row * 32 + column]));
                        } else {
                            line.push_str(&format!(" {:02X} ", bytes[row * 32 + column]));
                        }
                    }
                    self.resource_preview.push(line);
                }
            }
            AssetKind::Palette => {
                self.resource_preview
                    .push("32 raw palette indices; no RGB palette inferred".into());
                for row in bytes.chunks(8) {
                    self.resource_preview.push(
                        row.iter()
                            .map(|byte| format!("{byte:02X}"))
                            .collect::<Vec<_>>()
                            .join(" "),
                    );
                }
            }
            AssetKind::PointerTable { .. } => {
                self.resource_preview
                    .push("Declared little-endian CPU pointers:".into());
                for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate().take(12) {
                    let address = u16::from_le_bytes(*pair);
                    let mapping = self.cartridge.cpu(self.context, address);
                    let target = mapping.file.map_or_else(
                        || format!("{:?}", mapping.status),
                        |offset| format!("FO {:X} ({:?})", offset.get(), mapping.status),
                    );
                    self.resource_preview
                        .push(format!("{index}: CPU ${address:04X} -> {target}"));
                }
                if bytes.len() / 2 > 12 {
                    self.resource_preview.push(format!(
                        "{} more entries; G opens raw table",
                        bytes.len() / 2 - 12
                    ));
                }
            }
            AssetKind::Text { .. } => {
                let shown = &bytes[..bytes.len().min(64)];
                self.resource_preview.push(format!(
                    "Raw text: {}",
                    super::escaped_text(&String::from_utf8_lossy(shown))
                ));
                if bytes.len() > shown.len() {
                    self.resource_preview.push(format!(
                        "{} additional raw bytes",
                        bytes.len() - shown.len()
                    ));
                }
            }
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_nes_panel(&mut self) {
        match Panel::new(&mut self.editor) {
            Ok(panel) => self.dialog = Some(Dialog::Nes(Box::new(panel))),
            Err(error) => self.notice(error),
        }
    }

    pub(super) fn nes_key(&mut self, mut panel: Panel, key: KeyEvent) {
        if !panel.is_current(&self.editor) {
            if key.code != KeyCode::Esc {
                self.notice("NES view is stale; reopen cartridge metadata");
                self.dialog = Some(Dialog::Nes(Box::new(panel)));
            }
            return;
        }
        if let Some(mut input) = panel.input.take() {
            match key.code {
                KeyCode::Esc => panel.message = "Input canceled".into(),
                KeyCode::Backspace => {
                    match &mut input {
                        Input::Profile(text) | Input::AssetByte(text) | Input::Header(text) => {
                            text.pop();
                        }
                    }
                    panel.input = Some(input);
                }
                KeyCode::Char(character) => {
                    let text = match &mut input {
                        Input::Profile(text) | Input::AssetByte(text) | Input::Header(text) => text,
                    };
                    if text.len() < 512 && !character.is_control() {
                        text.push(character);
                    }
                    panel.input = Some(input);
                }
                KeyCode::Enter => match input {
                    Input::Profile(path) => {
                        let result = (|| {
                            let mut file = File::open(&path).map_err(|error| error.to_string())?;
                            let mut bytes = Vec::new();
                            Read::by_ref(&mut file)
                                .take(64 * 1024 + 1)
                                .read_to_end(&mut bytes)
                                .map_err(|error| error.to_string())?;
                            let profile = AssetProfile::from_json(&bytes)
                                .map_err(|error| error.to_string())?;
                            let views = profile
                                .resolve(self.editor.document_mut(), &panel.cartridge)
                                .map_err(|error| error.to_string())?;
                            Ok::<_, String>((profile, views))
                        })();
                        match result {
                            Ok((profile, views)) => {
                                panel.message =
                                    format!("Loaded {} declared resources", views.len());
                                panel.profile = Some(profile);
                                panel.resources = views;
                                panel.selected = 0;
                                panel.resource_focus = false;
                                panel.resource_x = 0;
                                panel.resource_y = 0;
                                panel.reload_resource(&mut self.editor);
                            }
                            Err(error) => panel.message = error,
                        }
                    }
                    Input::AssetByte(text) => {
                        let result = (|| {
                            let (index, value) =
                                text.split_once('=').ok_or("Use decimal index=HH")?;
                            let index = index
                                .trim()
                                .parse::<u64>()
                                .map_err(|_| "Invalid byte index")?;
                            let value =
                                u8::from_str_radix(value.trim().trim_start_matches("0x"), 16)
                                    .map_err(|_| "Invalid hexadecimal byte")?;
                            panel
                                .resources
                                .get(panel.selected)
                                .ok_or("No resource selected")?
                                .preview_byte(self.editor.document_mut(), index, value)
                                .map_err(|_| "Resource edit is unavailable or stale")
                        })();
                        match result {
                            Ok(edit) => panel.pending = Some(Pending::Asset(edit)),
                            Err(error) => panel.message = error.into(),
                        }
                    }
                    Input::Header(text) => {
                        let result = (|| {
                            let (field, value) =
                                text.split_once('=').ok_or("Use M=0/1, B=0/1, or T=0..3")?;
                            let field = match field.trim().to_ascii_uppercase().as_str() {
                                "M" => HeaderEditField::Mirroring,
                                "B" => HeaderEditField::Battery,
                                "T" => HeaderEditField::Timing,
                                _ => return Err("Unknown NES header field"),
                            };
                            let value = value
                                .trim()
                                .parse::<u8>()
                                .map_err(|_| "Invalid header value")?;
                            HeaderEdit::preview(
                                self.editor.document_mut(),
                                &panel.cartridge,
                                field,
                                value,
                            )
                            .map_err(|_| "Header field or value cannot be edited safely")
                        })();
                        match result {
                            Ok(edit) => panel.pending = Some(Pending::Header(edit)),
                            Err(error) => panel.message = error.into(),
                        }
                    }
                },
                _ => panel.input = Some(input),
            }
            self.dialog = Some(Dialog::Nes(Box::new(panel)));
            return;
        }
        if let Some(pending) = panel.pending.take() {
            match key.code {
                KeyCode::Enter => {
                    let result = match pending {
                        Pending::Tile(edit) => self.editor.stage_nes_tile_edit(&edit),
                        Pending::Asset(edit) => self.editor.stage_nes_asset_edit(&edit),
                        Pending::Header(edit) => self.editor.stage_nes_header_edit(&edit),
                    };
                    match result {
                        Ok(true) => {
                            self.notice("NES edit staged; reopen the cartridge view to inspect the new revision");
                            return;
                        }
                        Ok(false) => panel.message = "No byte changed".into(),
                        Err(error) => panel.message = error.to_string(),
                    }
                }
                KeyCode::Esc => panel.message = "Edit review canceled".into(),
                _ => {
                    panel.pending = Some(pending);
                    panel.message = "Enter applies the reviewed change; Esc cancels".into();
                }
            }
            self.dialog = Some(Dialog::Nes(Box::new(panel)));
            return;
        }
        match key.code {
            KeyCode::Esc if panel.page == Page::Resources && panel.resource_focus => {
                panel.resource_focus = false;
                panel.message = "Returned to resource list".into();
            }
            KeyCode::Esc => return,
            KeyCode::Tab => {
                panel.page = match panel.page {
                    Page::Summary => Page::Tiles,
                    Page::Tiles => Page::Resources,
                    Page::Resources => Page::Code,
                    Page::Code => Page::Summary,
                };
                if panel.page == Page::Tiles {
                    panel.reload_tile(&mut self.editor);
                } else if panel.page == Page::Resources {
                    panel.reload_resource(&mut self.editor);
                } else if panel.page == Page::Code {
                    if let Some(reset) = panel.vectors.map(|vectors| vectors[1])
                        && reset.target.file.is_some()
                    {
                        panel.code_start = reset.address;
                        panel.code_selected = 0;
                        panel.code_scroll_history.clear();
                        panel.reload_code(&mut self.editor);
                    } else {
                        panel.code_rows.clear();
                        panel.message = "Reset vector has no qualified PRG target".into();
                    }
                }
            }
            KeyCode::Char('t' | 'T') => {
                panel.page = Page::Tiles;
                panel.reload_tile(&mut self.editor);
            }
            KeyCode::Char('r' | 'R') => {
                panel.page = Page::Resources;
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Char('d' | 'D') => {
                if let Some(reset) = panel.vectors.map(|vectors| vectors[1])
                    && reset.target.file.is_some()
                {
                    panel.page = Page::Code;
                    panel.code_start = reset.address;
                    panel.code_selected = 0;
                    panel.code_history.clear();
                    panel.code_scroll_history.clear();
                    panel.reload_code(&mut self.editor);
                    panel.message = "Reset vector opened in 2A03 disassembly".into();
                } else {
                    panel.message = "Reset vector has no qualified PRG target".into();
                }
            }
            KeyCode::Char('p' | 'P') => {
                let count = panel.cartridge.prg_bank_count();
                let next = panel
                    .context
                    .prg
                    .map_or(0, |bank| (bank + 1) % count.max(1));
                match panel.cartridge.select_prg(&mut panel.context, next) {
                    Ok(()) => {
                        panel.message =
                            format!("Selected PRG bank {next}; runtime state remains unknown");
                        panel.reload_resource(&mut self.editor);
                        panel.reload_vectors(&mut self.editor);
                        panel.code_history.clear();
                        panel.code_scroll_history.clear();
                        if panel.page == Page::Code {
                            panel.reload_code(&mut self.editor);
                        }
                    }
                    Err(error) => panel.message = error.into(),
                }
            }
            KeyCode::Char('c' | 'C') => {
                let count = panel.cartridge.chr_bank_count();
                let next = panel
                    .context
                    .chr
                    .map_or(0, |bank| (bank + 1) % count.max(1));
                match panel.cartridge.select_chr(&mut panel.context, next) {
                    Ok(()) => {
                        panel.message =
                            format!("Selected CHR bank {next}; runtime state remains unknown");
                        panel.reload_tile(&mut self.editor);
                        panel.reload_resource(&mut self.editor);
                        panel.reload_vectors(&mut self.editor);
                    }
                    Err(error) => panel.message = error.into(),
                }
            }
            KeyCode::Char('l' | 'L') if panel.page == Page::Resources => {
                panel.input = Some(Input::Profile(String::new()));
            }
            KeyCode::Char('e' | 'E')
                if panel.page == Page::Resources && !panel.resources.is_empty() =>
            {
                panel.input = Some(Input::AssetByte(String::new()));
            }
            KeyCode::Char('e' | 'E') if panel.page == Page::Summary => {
                panel.input = Some(Input::Header(String::new()));
            }
            KeyCode::Char(digit @ '1'..='3') if panel.page == Page::Code => {
                let index = usize::from(digit as u8 - b'1');
                if let Some(vector) = panel.vectors.map(|vectors| vectors[index])
                    && vector.target.file.is_some()
                {
                    panel.code_history.push(panel.code_start);
                    if panel.code_history.len() > 64 {
                        panel.code_history.remove(0);
                    }
                    panel.code_start = vector.address;
                    panel.code_selected = 0;
                    panel.code_scroll_history.clear();
                    panel.reload_code(&mut self.editor);
                    panel.message = format!("{} vector: CPU ${:04X}", vector.name, vector.address);
                } else {
                    panel.message = "Vector target is unresolved for this bank context".into();
                }
            }
            KeyCode::Char(digit @ '1'..='3') if panel.page == Page::Summary => {
                let index = usize::from(digit as u8 - b'1');
                if let Some(target) = panel.vectors.and_then(|vectors| vectors[index].target.file) {
                    match self.editor.dispatch(Command::GotoFileTarget(target)) {
                        Ok(_) => return,
                        Err(error) => panel.message = error.to_string(),
                    }
                } else {
                    panel.message =
                        "Vector target is unresolved for the current bank context".into();
                }
            }
            KeyCode::Enter if panel.page == Page::Resources => {
                if panel
                    .resources
                    .get(panel.selected)
                    .is_some_and(|view| view.kind == AssetKind::Nametable)
                {
                    panel.resource_focus = !panel.resource_focus;
                    panel.message = if panel.resource_focus {
                        "Map focused: arrows select a cell; G follows its tile ID".into()
                    } else {
                        "Returned to resource list".into()
                    };
                }
            }
            KeyCode::Enter if panel.page == Page::Code => {
                if let Some(row) = panel.code_rows.get(panel.code_selected) {
                    if let (Some(branch), Some(_)) = (
                        row.instruction.branch,
                        row.target.filter(|target| target.file.is_some()),
                    ) {
                        panel.code_history.push(panel.code_start);
                        if panel.code_history.len() > 64 {
                            panel.code_history.remove(0);
                        }
                        panel.code_start = branch;
                        panel.code_selected = 0;
                        panel.code_scroll_history.clear();
                        panel.reload_code(&mut self.editor);
                        panel.message =
                            format!("Followed direct branch to CPU ${:04X}", panel.code_start);
                    } else {
                        panel.message = "No uniquely file-backed direct branch on this row".into();
                    }
                }
            }
            KeyCode::Backspace if panel.page == Page::Code => {
                if let Some(start) = panel.code_history.pop() {
                    panel.code_start = start;
                    panel.code_selected = 0;
                    panel.code_scroll_history.clear();
                    panel.reload_code(&mut self.editor);
                    panel.message = format!("Returned to CPU ${start:04X}");
                }
            }
            KeyCode::Char('g' | 'G') => {
                let target = match panel.page {
                    Page::Summary => panel
                        .cartridge
                        .bank_range(
                            hiewbie_core::formats::nes::AddressDomain::PrgBank,
                            panel.context.prg.unwrap_or(0),
                        )
                        .map(|range| range.offset),
                    Page::Tiles => panel
                        .tile_bank()
                        .and_then(|bank| {
                            panel.cartridge.bank_range(
                                hiewbie_core::formats::nes::AddressDomain::ChrBank,
                                bank,
                            )
                        })
                        .and_then(|range| range.offset.get().checked_add(panel.tile * 16))
                        .map(hiewbie_core::FileOffset::new),
                    Page::Resources => panel.resources.get(panel.selected).and_then(|view| {
                        if panel.resource_focus && view.kind == AssetKind::Nametable {
                            view.offset
                                .get()
                                .checked_add(
                                    u64::from(panel.resource_y) * 32 + u64::from(panel.resource_x),
                                )
                                .map(hiewbie_core::FileOffset::new)
                        } else {
                            Some(view.offset)
                        }
                    }),
                    Page::Code => panel
                        .code_rows
                        .get(panel.code_selected)
                        .map(|row| row.source),
                };
                if let Some(target) = target {
                    match self.editor.dispatch(Command::GotoFileTarget(target)) {
                        Ok(_) => return,
                        Err(error) => panel.message = error.to_string(),
                    }
                } else {
                    panel.message = "No complete physical target is available".into();
                }
            }
            KeyCode::Up if panel.page == Page::Resources && panel.resource_focus => {
                panel.resource_y = panel.resource_y.saturating_sub(1);
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Down if panel.page == Page::Resources && panel.resource_focus => {
                panel.resource_y = (panel.resource_y + 1).min(29);
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Left if panel.page == Page::Resources && panel.resource_focus => {
                panel.resource_x = panel.resource_x.saturating_sub(1);
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Right if panel.page == Page::Resources && panel.resource_focus => {
                panel.resource_x = (panel.resource_x + 1).min(31);
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Up if panel.page == Page::Resources => {
                panel.selected = panel.selected.saturating_sub(1);
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Down if panel.page == Page::Resources => {
                panel.selected = (panel.selected + 1).min(panel.resources.len().saturating_sub(1));
                panel.reload_resource(&mut self.editor);
            }
            KeyCode::Up if panel.page == Page::Code => {
                if panel.code_selected > 0 {
                    panel.code_selected -= 1;
                } else if let Some(start) = panel.code_scroll_history.pop() {
                    panel.code_start = start;
                    panel.reload_code(&mut self.editor);
                }
            }
            KeyCode::Down if panel.page == Page::Code => {
                if panel.code_selected + 1 < panel.code_rows.len() {
                    panel.code_selected += 1;
                } else if let Some(first) = panel.code_rows.first() {
                    let Some(next) = panel
                        .code_start
                        .checked_add(u16::from(first.instruction.len))
                    else {
                        panel.message = "End of CPU address space".into();
                        self.dialog = Some(Dialog::Nes(Box::new(panel)));
                        return;
                    };
                    if panel.cartridge.cpu(panel.context, next).file.is_none() {
                        panel.message = "Next CPU instruction has no qualified PRG backing".into();
                        self.dialog = Some(Dialog::Nes(Box::new(panel)));
                        return;
                    }
                    panel.code_scroll_history.push(panel.code_start);
                    if panel.code_scroll_history.len() > 64 {
                        panel.code_scroll_history.remove(0);
                    }
                    panel.code_start = next;
                    panel.reload_code(&mut self.editor);
                    panel.code_selected = panel.code_rows.len().saturating_sub(1);
                }
            }
            KeyCode::Up if panel.page == Page::Tiles => panel.y = panel.y.saturating_sub(1),
            KeyCode::Down if panel.page == Page::Tiles => panel.y = (panel.y + 1).min(7),
            KeyCode::Left if panel.page == Page::Tiles => panel.x = panel.x.saturating_sub(1),
            KeyCode::Right if panel.page == Page::Tiles => panel.x = (panel.x + 1).min(7),
            KeyCode::Char('[') if panel.page == Page::Tiles => {
                panel.tile = panel.tile.saturating_sub(1);
                panel.reload_tile(&mut self.editor);
            }
            KeyCode::Char(']') if panel.page == Page::Tiles => {
                panel.tile = (panel.tile + 1).min(511);
                panel.reload_tile(&mut self.editor);
            }
            KeyCode::Char(color @ '0'..='3') if panel.page == Page::Tiles => {
                if let Some(bank) = panel.tile_bank() {
                    match TileEdit::preview(
                        self.editor.document_mut(),
                        &panel.cartridge,
                        bank,
                        panel.tile,
                        panel.x,
                        panel.y,
                        color as u8 - b'0',
                    ) {
                        Ok(edit) => panel.pending = Some(Pending::Tile(edit)),
                        Err(error) => panel.message = error.to_string(),
                    }
                } else {
                    panel.message = "Select a CNROM CHR bank first".into();
                }
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Nes(Box::new(panel)));
    }
}
