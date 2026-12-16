//! Native NES pages share the document, cursor and view mode with the editor.

use hiewbie_core::formats::nes::{
    AddressDomain, AssetByteEdit, AssetKind, AssetProfile, AssetView, BackgroundPreview,
    BankContext, Cartridge, HeaderEdit, HeaderEditField, MapperProfile, Mapping, NametableCell,
    Tile, TileEdit,
};
use hiewbie_core::formats::{FileRange, StructureKind, StructureRecord};
use hiewbie_core::{ByteSource, Editor, Error, FileOffset, ViewMode};

use super::field::TextField;
use super::modal_keys::{self, Binding};
use super::mouse::ListGesture;
use super::{
    AnalysisPage, Command, Dialog, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction,
};

mod header;
mod render;
pub(super) use render::{render_header, render_structures};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    Header,
    Flags,
    Fields,
    Banks,
    Tiles,
    Resources,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Flags,
    Fields,
    GoHeader,
    DecodeReset,
    Banks,
    Tiles,
    Resources,
    Reset,
    Vector(usize),
    Header,
    Help,
    Edit,
    EnterValue,
    Field(usize),
    Load,
    Store,
    Mark,
    Source,
    SelectBank(AddressDomain),
    Move(KeyCode),
    Paint(u8),
    Plane(bool),
    Attribute,
    Background,
    Follow,
}

#[derive(Clone, Copy)]
enum Input {
    Profile,
    Store,
    AssetByte,
    Header(HeaderEditField),
}

enum Pending {
    Tile(TileEdit),
    Asset(AssetByteEdit),
    Header(HeaderEdit),
}

#[derive(Default)]
struct ResourceCursor {
    focused: bool,
    graphic: bool,
    x: u8,
    y: u8,
    index: usize,
}

/// Text and hex offsets and their following spaces occupy six and five
/// cells respectively. The cursor always identifies a byte across resizes.
fn resource_stride(kind: &AssetKind, content_width: u16) -> usize {
    if matches!(kind, AssetKind::Text { .. }) {
        usize::from(content_width.saturating_sub(6)).clamp(1, 60)
    } else {
        usize::from(content_width.saturating_sub(5) / 3).clamp(1, 16)
    }
}

pub(super) struct Panel {
    cartridge: Cartridge,
    context: BankContext,
    page: Page,
    tile_parent: Option<Page>,
    header_note: usize,
    field_row: usize,
    choice: Option<header::Choice>,
    bank_domain: AddressDomain,
    bank: u64,
    chr_bank: Option<u64>,
    tile: u64,
    tile_cache: Option<(FileOffset, Tile)>,
    x: u8,
    y: u8,
    profile: Option<AssetProfile>,
    resources: Vec<AssetView>,
    selected: usize,
    cursor: ResourceCursor,
    preview: Vec<u8>,
    pointers: Vec<Mapping>,
    background: Option<BackgroundPreview>,
    tile_palette: Option<[[u8; 3]; 4]>,
    input: Option<(Input, TextField)>,
    pending: Option<Pending>,
    message: String,
    alert: Option<String>,
    pub(super) help: Option<Help>,
}

impl Panel {
    pub(super) fn paste_limit(&self) -> Option<usize> {
        if self.help.is_some() || self.alert.is_some() {
            return None;
        }
        self.input.as_ref().map(|(_, input)| input.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.alert.is_none()
            && let Some((_, field)) = &mut self.input
            && let Err(error) = field.paste(data)
        {
            self.alert = Some(error.into());
        }
    }

    fn new<S: ByteSource>(editor: &mut Editor<S>, header_note: usize) -> Result<Self, Error> {
        editor.refresh_analysis();
        let context = editor.nes_bank_context();
        let cartridge = editor
            .executable()
            .and_then(|image| image.nes.clone())
            .ok_or(Error::Unavailable("No current NES cartridge"))?;
        let cursor = editor.cursor().get();
        let in_chr = cursor
            .checked_sub(cartridge.chr.start)
            .filter(|&n| n < cartridge.chr.available);
        let prg_bank = cursor
            .checked_sub(cartridge.prg.start)
            .filter(|&n| n < cartridge.prg.available)
            .map(|n| n / 16384);
        let chr_bank =
            if cartridge.profile == MapperProfile::Cnrom && cartridge.chr_bank_count() > 1 {
                context.chr
            } else {
                Some(in_chr.unwrap_or(0) / 8192)
            };
        let (bank_domain, bank) = if let Some(n) = in_chr {
            (AddressDomain::ChrBank, n / 8192)
        } else {
            (
                AddressDomain::PrgBank,
                prg_bank.or(context.prg).unwrap_or(0),
            )
        };
        let mut panel = Self {
            cartridge,
            context,
            page: Page::Header,
            tile_parent: None,
            header_note,
            field_row: 0,
            choice: None,
            bank_domain,
            bank,
            chr_bank,
            tile: in_chr.unwrap_or(0) % 8192 / 16,
            tile_cache: None,
            x: 0,
            y: 0,
            profile: None,
            resources: Vec::new(),
            selected: 0,
            cursor: ResourceCursor::default(),
            preview: Vec::new(),
            pointers: Vec::new(),
            background: None,
            tile_palette: None,
            input: None,
            pending: None,
            message: String::new(),
            alert: None,
            help: None,
        };
        if let Err(error) = panel.refresh_views(editor) {
            panel.alert = Some(error.to_string());
        }
        Ok(panel)
    }

    fn is_current<S: ByteSource>(&self, editor: &Editor<S>) -> bool {
        self.cartridge.is_current(editor.document())
            && self.context == editor.nes_bank_context()
            && editor.executable().is_some_and(|image| image.nes.is_some())
    }

    fn refresh_views<S: ByteSource>(&mut self, editor: &mut Editor<S>) -> Result<(), Error> {
        self.context = editor.nes_bank_context();
        self.cartridge = editor
            .executable()
            .and_then(|image| image.nes.clone())
            .ok_or(Error::Unavailable("NES analysis is stale"))?;
        self.profile = editor.nes_profile().cloned();
        self.tile_palette = None;
        self.background = None;
        self.resources.clear();
        self.preview.clear();
        self.pointers.clear();
        if let Some(profile) = &self.profile {
            self.resources = profile.resolve(editor.document_mut(), &self.cartridge)?;
        }
        self.reload(editor)
    }

    fn reload<S: ByteSource>(&mut self, editor: &mut Editor<S>) -> Result<(), Error> {
        match self.page {
            Page::Header | Page::Flags | Page::Fields | Page::Banks => {}
            Page::Tiles => {
                self.tile_cache = None;
                if let Some(bank) = self.chr_bank
                    && self
                        .cartridge
                        .bank_range(AddressDomain::ChrBank, bank)
                        .is_some()
                {
                    self.tile_cache = Some(Tile::read(
                        editor.document_mut(),
                        &self.cartridge,
                        bank,
                        self.tile,
                    )?);
                }
            }
            Page::Resources => {
                self.preview.clear();
                self.pointers.clear();
                self.background = None;
                if let Some(view) = self.resources.get(self.selected) {
                    if let Some(profile) = &self.profile {
                        self.background = profile.background(
                            editor.document_mut(),
                            &self.cartridge,
                            view.name(),
                        )?;
                    }
                    if matches!(view.kind(), AssetKind::PointerTable { .. }) {
                        self.pointers = view.pointer_targets(
                            editor.document_mut(),
                            &self.cartridge,
                            self.context,
                        )?;
                    }
                    self.preview = if matches!(view.kind(), AssetKind::RlePairs { .. }) {
                        view.decoded(editor.document_mut())?
                    } else {
                        view.read(editor.document_mut())?
                    };
                }
            }
        }
        Ok(())
    }

    fn decoded_resource(&self) -> bool {
        self.page == Page::Resources
            && self
                .resources
                .get(self.selected)
                .is_some_and(|view| matches!(view.kind(), AssetKind::RlePairs { .. }))
    }

    fn select_row<S: ByteSource>(&mut self, editor: &mut Editor<S>, row: usize) -> bool {
        if self.alert.is_some()
            || self.input.is_some()
            || self.pending.is_some()
            || self.help.is_some()
        {
            return false;
        }
        if let Some(choice) = &mut self.choice {
            if row >= header::options(choice.field).len() {
                return false;
            }
            choice.selected = row as u8;
            return true;
        }
        match self.page {
            Page::Fields if row < header::ROWS => self.field_row = row,
            Page::Banks if (row as u64) < self.bank_count() => self.bank = row as u64,
            Page::Resources if self.cursor.focused && row < self.pointers.len() => {
                self.cursor.index = row;
            }
            Page::Resources if !self.cursor.focused && row < self.resources.len() => {
                if self.selected != row {
                    self.selected = row;
                    self.cursor = ResourceCursor::default();
                    if let Err(error) = self.reload(editor) {
                        self.alert = Some(error.to_string());
                    }
                }
            }
            _ => return false,
        }
        self.message.clear();
        true
    }

    fn functions(&self) -> Vec<Binding<Action>> {
        use Action::*;
        if matches!(self.page, Page::Header | Page::Flags)
            || self.alert.is_some()
            || self.choice.is_some()
            || self.input.is_some()
            || self.pending.is_some()
        {
            return Vec::new();
        }
        let mut keys = vec![Binding::help_key(Help).documented("Show NES cartridge keys")];
        if self.page == Page::Fields {
            keys.push(
                Binding::new(3, "Edit", Edit)
                    .documented("Choose a value for the selected field")
                    .disabled_if(
                        header::field(self.field_row, &self.cartridge).is_none(),
                        "This byte is for inspection only",
                    ),
            );
            keys.push(Binding::new(4, "Bytes", Source).documented("Open the selected byte in Hex"));
            return keys;
        }
        let source = self.source().is_some();
        keys.push(
            Binding::new(2, "Mark", Mark)
                .documented("Mark the full source range in Hex for block export")
                .disabled_if(!source, "No physical bytes to mark"),
        );
        if self.page == Page::Resources {
            keys.push(
                Binding::new(3, "Edit", Edit)
                    .documented("Review the selected source byte")
                    .disabled_if(!source, "Load a profile first")
                    .disabled_if(
                        self.decoded_resource(),
                        "No inverse for this transformation",
                    ),
            );
        }
        keys.push(
            Binding::new(4, "Bytes", Source)
                .documented("Go to the selected source in Hex")
                .disabled_if(!source, "No physical source selected"),
        );
        keys.push(Binding::new(5, "Entry", Reset).documented("Go to RESET in the current mode"));
        if self.page != Page::Banks {
            keys.push(
                Binding::new(6, "Banks", Banks).documented("Browse physical PRG and CHR banks"),
            );
        }
        if self.page != Page::Tiles {
            keys.push(Binding::new(7, "Tiles", Tiles).documented("Preview CHR tiles"));
        }
        keys.push(Binding::new(8, "Header", Header).documented("Return to the cartridge header"));
        if self.page == Page::Resources {
            keys.push(
                Binding::new(9, "Store", Store)
                    .documented("Write the resource or decoded output to a new file")
                    .disabled_if(!source || self.preview.is_empty(), "No resource to export"),
            );
            keys.push(Binding::new(10, "Load", Load).documented("Load an explicit asset profile"));
        } else {
            keys.push(
                Binding::new(9, "Assets", Resources).documented("Inspect declared resources"),
            );
        }
        keys
    }

    fn shortcut(&self, key: KeyEvent) -> Option<Action> {
        use Action::*;
        if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            return None;
        }
        Some(match key.code {
            KeyCode::Char('m' | 'M') if self.page == Page::Fields => Field(header::MIRROR),
            KeyCode::Char('b' | 'B') if self.page == Page::Fields => Field(header::BATTERY),
            KeyCode::Char('t' | 'T') if self.page == Page::Fields => Field(header::TIMING),
            KeyCode::Tab | KeyCode::Char('=') if self.page == Page::Fields => EnterValue,
            KeyCode::Tab => match self.page {
                Page::Header | Page::Flags | Page::Fields => return None,
                Page::Banks => Tiles,
                Page::Tiles => Resources,
                Page::Resources => Banks,
            },
            KeyCode::Char('d' | 'D') => DecodeReset,
            KeyCode::Char('t' | 'T') => Tiles,
            KeyCode::Char('r' | 'R') => Resources,
            KeyCode::Char('p' | 'P') => SelectBank(AddressDomain::PrgBank),
            KeyCode::Char('c' | 'C') => SelectBank(AddressDomain::ChrBank),
            KeyCode::Char('l' | 'L') if self.page == Page::Resources => Load,
            KeyCode::Char('e' | 'E') if self.page == Page::Banks => Fields,
            KeyCode::Char('e' | 'E') if self.page == Page::Resources => Edit,
            KeyCode::Char('s' | 'S') if self.decoded_resource() => Store,
            KeyCode::Char('g' | 'G') => Source,
            KeyCode::Char('l' | 'L') if self.page == Page::Tiles => Plane(false),
            KeyCode::Char('h' | 'H') if self.page == Page::Tiles => Plane(true),
            KeyCode::Char('a' | 'A') if self.page == Page::Resources => Attribute,
            KeyCode::Char(digit @ '1'..='3') if self.page == Page::Banks => {
                Vector(usize::from(digit as u8 - b'1'))
            }
            KeyCode::Char(color @ '0'..='3') if self.page == Page::Tiles => {
                Paint(color as u8 - b'0')
            }
            KeyCode::Char(' ') if self.page == Page::Resources => Background,
            KeyCode::Enter => Follow,
            code @ (KeyCode::Left
            | KeyCode::Right
            | KeyCode::Up
            | KeyCode::Down
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::Char('[' | ']')) => Move(code),
            _ => return None,
        })
    }

    fn source(&self) -> Option<FileRange> {
        match self.page {
            Page::Header | Page::Flags => None,
            Page::Fields => Some(FileRange {
                offset: FileOffset::new(header::byte(self.field_row) as u64),
                len: 1,
            }),
            Page::Banks => self.cartridge.bank_range(self.bank_domain, self.bank),
            Page::Tiles => self
                .tile_cache
                .map(|(offset, _)| FileRange { offset, len: 16 }),
            Page::Resources => self.resources.get(self.selected).map(AssetView::source),
        }
    }

    fn asset_index(&self, attribute: bool) -> Result<u64, Error> {
        if self.cursor.focused
            && let Some(view) = self.resources.get(self.selected)
        {
            let (x, y) = (u64::from(self.cursor.x), u64::from(self.cursor.y));
            match view.kind() {
                AssetKind::Nametable if attribute => return Ok(960 + (y / 4) * 8 + x / 4),
                AssetKind::Nametable => return Ok(y * 32 + x),
                AssetKind::PointerTable { .. } if !attribute => {
                    return Ok(self.cursor.index as u64 * 2);
                }
                AssetKind::Text { .. } | AssetKind::Palette if !attribute => {
                    return Ok(self.cursor.index as u64);
                }
                _ => {}
            }
        }
        if attribute {
            return Err(Error::Unavailable("Select a nametable cell first"));
        }
        Ok(0)
    }

    fn source_byte(&self, attribute: bool) -> Result<FileOffset, Error> {
        if self.page == Page::Resources
            && let Some(view) = self.resources.get(self.selected)
        {
            return view.byte_offset(self.asset_index(attribute)?);
        }
        if attribute {
            return Err(Error::Unavailable("Select a nametable cell first"));
        }
        self.source()
            .map(|r| r.offset)
            .ok_or(Error::Unavailable("No physical source selected"))
    }

    fn bank_count(&self) -> u64 {
        match self.bank_domain {
            AddressDomain::PrgBank => self.cartridge.prg_bank_count(),
            _ => self.cartridge.chr_bank_count(),
        }
    }

    fn move_cursor<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        code: KeyCode,
        area_width: u16,
    ) -> Result<(), Error> {
        use KeyCode::*;
        let advance = |value: u64, count: u64| {
            let last = count.saturating_sub(1);
            match code {
                Up | Char('[') => value.saturating_sub(1),
                Down | Char(']') => value.saturating_add(1).min(last),
                PageUp => value.saturating_sub(8),
                PageDown => value.saturating_add(8).min(last),
                Home => 0,
                End => last,
                _ => value,
            }
        };
        match self.page {
            Page::Header | Page::Flags => {}
            Page::Fields => {
                self.field_row = advance(self.field_row as u64, header::ROWS as u64) as usize
            }
            Page::Banks => {
                if matches!(code, Left | Right) {
                    self.bank_domain = if code == Left {
                        AddressDomain::PrgBank
                    } else {
                        AddressDomain::ChrBank
                    };
                    self.bank = if code == Left {
                        self.context.prg
                    } else {
                        self.chr_bank
                    }
                    .unwrap_or(0)
                    .min(self.bank_count().saturating_sub(1));
                } else {
                    self.bank = advance(self.bank, self.bank_count());
                }
            }
            Page::Tiles => match code {
                Left => self.x = self.x.saturating_sub(1),
                Right => self.x = (self.x + 1).min(7),
                Up => self.y = self.y.saturating_sub(1),
                Down => self.y = (self.y + 1).min(7),
                _ => {
                    self.tile = advance(self.tile, 512);
                    self.reload(editor)?;
                }
            },
            Page::Resources if !self.cursor.focused => {
                self.selected = advance(self.selected as u64, self.resources.len() as u64) as usize;
                self.cursor = ResourceCursor::default();
                self.reload(editor)?;
            }
            Page::Resources if !self.pointers.is_empty() => {
                self.cursor.index =
                    advance(self.cursor.index as u64, self.pointers.len() as u64) as usize;
            }
            Page::Resources
                if self.resources.get(self.selected).is_some_and(|v| {
                    matches!(
                        v.kind(),
                        AssetKind::Text { .. } | AssetKind::Palette | AssetKind::RlePairs { .. }
                    )
                }) =>
            {
                // Inset surface, border and inner margin take four cells on each side.
                let kind = self.resources[self.selected].kind();
                let width = resource_stride(kind, area_width.saturating_sub(8));
                let idx = self.cursor.index;
                let last = self.preview.len().saturating_sub(1);
                self.cursor.index = match code {
                    Left if !self.decoded_resource() => idx.saturating_sub(1),
                    Right if !self.decoded_resource() => idx.saturating_add(1),
                    Char('[') if self.decoded_resource() => idx.saturating_sub(width),
                    Char(']') if self.decoded_resource() => idx.saturating_add(width),
                    Up => idx.saturating_sub(width),
                    Down => idx.saturating_add(width),
                    PageUp => idx.saturating_sub(width * 8),
                    PageDown => idx.saturating_add(width * 8),
                    Home => 0,
                    End => last,
                    _ => idx,
                }
                .min(last);
            }
            Page::Resources => match code {
                Left => self.cursor.x = self.cursor.x.saturating_sub(1),
                Right => self.cursor.x = (self.cursor.x + 1).min(31),
                _ => self.cursor.y = advance(u64::from(self.cursor.y), 30) as u8,
            },
        }
        Ok(())
    }

    fn select_bank<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        domain: AddressDomain,
        bank: u64,
    ) -> Result<(), Error> {
        match domain {
            AddressDomain::PrgBank => editor.select_nes_prg_bank(bank)?,
            AddressDomain::ChrBank => {
                editor.select_nes_chr_bank(bank)?;
                self.chr_bank = Some(bank);
            }
            _ => return Err(Error::Unavailable("Choose a PRG or CHR bank")),
        }
        self.bank_domain = domain;
        self.bank = bank;
        self.refresh_views(editor)
    }

    fn finish_input<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        kind: Input,
        text: &str,
    ) -> Result<(), Error> {
        match kind {
            Input::Store => {
                return Err(Error::Unavailable("Use the native file export prompt"));
            }
            Input::Profile => {
                let profile = crate::nes_output::load_profile(std::path::Path::new(text))
                    .map_err(|error| Error::Analysis(error.to_string()))?;
                editor.set_nes_profile(profile)?;
                self.selected = 0;
                self.cursor = ResourceCursor::default();
                self.refresh_views(editor)?;
            }
            Input::AssetByte => {
                let (index, value) = if let Some((index, value)) = text.split_once('=') {
                    (
                        index
                            .trim()
                            .parse::<u64>()
                            .map_err(|_| Error::Unavailable("Invalid byte index"))?,
                        value,
                    )
                } else {
                    (self.asset_index(false)?, text)
                };
                let value = u8::from_str_radix(value.trim().trim_start_matches("0x"), 16)
                    .map_err(|_| Error::Unavailable("Invalid hexadecimal byte"))?;
                let view = self
                    .resources
                    .get(self.selected)
                    .ok_or(Error::Unavailable("Select an asset first"))?;
                self.pending = Some(Pending::Asset(view.preview_byte(
                    editor.document_mut(),
                    index,
                    value,
                )?));
            }
            Input::Header(field) => {
                let selected = text
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| Error::Unavailable("Invalid header value"))?;
                self.review_field(editor, header::Choice { field, selected })?;
            }
        }
        Ok(())
    }
}

impl Pending {
    fn first_change(&self) -> FileOffset {
        match self {
            Self::Header(edit) => edit.offset(),
            Self::Asset(edit) => edit.offset(),
            Self::Tile(edit) => Tile::pixel_source(edit.offset(), edit.x(), edit.y()).map_or(
                edit.offset(),
                |pixel| {
                    let row = usize::from(edit.y());
                    if edit.before().planes[row] == edit.after().planes[row] {
                        pixel.high
                    } else {
                        pixel.low
                    }
                },
            ),
        }
    }
}

pub(super) fn structure_target(
    cart: &Cartridge,
    context: BankContext,
    record: &StructureRecord,
) -> Option<FileRange> {
    match record.kind {
        StructureKind::CartridgeVector => cart
            .vector_entries(context)
            .into_iter()
            .flatten()
            .find(|entry| entry.source == record.record.offset)
            .and_then(|entry| entry.target.file)
            .map(|offset| FileRange { offset, len: 1 }),
        StructureKind::Cartridge if record.record.len == 16 => Some(record.record),
        _ => record.target,
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn open_nes_action(&mut self, action: Action, header_note: usize) {
        match Panel::new(&mut self.editor, header_note) {
            Ok(panel) => self.run_nes_action(panel, action),
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn nes_mouse(&mut self, gesture: ListGesture) -> Option<UiAction> {
        let code = match gesture {
            ListGesture::Select(row) | ListGesture::Activate(row) => {
                match self.dialog.as_mut()? {
                    Dialog::Analysis(dialog) if dialog.page == AnalysisPage::Structures => {
                        let image = self.editor.executable()?;
                        if image.nes.is_none()
                            || dialog.rows_stale(Some(image))
                            || row >= image.records.len()
                        {
                            return None;
                        }
                        dialog.selected = row;
                    }
                    Dialog::Nes(panel) if panel.is_current(&self.editor) => {
                        if !panel.select_row(&mut self.editor, row) {
                            return None;
                        }
                    }
                    _ => return None,
                }
                if matches!(gesture, ListGesture::Select(_)) {
                    return Some(UiAction::Continue);
                }
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    pub(super) fn nes_key(&mut self, mut panel: Panel, key: KeyEvent) -> UiAction {
        if !panel.is_current(&self.editor) {
            if key.code != KeyCode::Esc {
                panel.alert = Some("NES view is stale. Press Esc and reopen the header".into());
                panel.pending = None;
                panel.input = None;
                self.dialog = Some(Dialog::Nes(Box::new(panel)));
            }
            return UiAction::Continue;
        }
        if panel.alert.take().is_some() {
            if panel.page == Page::Header {
                self.run_nes_action(panel, Action::Header);
            } else {
                self.dialog = Some(Dialog::Nes(Box::new(panel)));
            }
            return UiAction::Continue;
        }
        let Some(key) = Help::route_key(&mut panel.help, key) else {
            self.dialog = Some(Dialog::Nes(Box::new(panel)));
            return UiAction::Continue;
        };
        panel.message.clear();
        if matches!(panel.page, Page::Header | Page::Flags) {
            self.run_nes_action(panel, Action::Header);
            return UiAction::Continue;
        }
        if let Some(mut choice) = panel.choice.take() {
            let last = (header::options(choice.field).len() - 1) as u8;
            match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    if let Err(error) = panel.review_field(&mut self.editor, choice) {
                        panel.alert = Some(error.to_string());
                    }
                }
                code => {
                    choice.selected = match code {
                        KeyCode::Home => 0,
                        KeyCode::End => last,
                        KeyCode::Up => choice.selected.saturating_sub(1),
                        KeyCode::Down => (choice.selected + 1).min(last),
                        _ => choice.selected,
                    };
                    panel.choice = Some(choice);
                }
            }
        } else if let Some(result) = modal_keys::action(&panel.functions(), key) {
            match result {
                Ok(action) => {
                    self.run_nes_action(panel, action);
                    return UiAction::Continue;
                }
                Err(message) => panel.alert = Some(message.into()),
            }
        } else if let Some((kind, mut field)) = panel.input.take() {
            match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter if matches!(kind, Input::Store) => {
                    let path = std::path::PathBuf::from(field.text());
                    panel.input = Some((kind, field));
                    self.dialog = Some(Dialog::Nes(Box::new(panel)));
                    return UiAction::SaveNesResource(path);
                }
                KeyCode::Enter => {
                    if let Err(error) = panel.finish_input(&mut self.editor, kind, &field.text()) {
                        panel.alert = Some(error.to_string());
                    }
                }
                _ => {
                    if let Err(error) = field.edit(key) {
                        panel.alert = Some(error.into());
                    }
                    panel.input = Some((kind, field));
                }
            }
        } else if let Some(pending) = panel.pending.take() {
            match key.code {
                KeyCode::Enter => {
                    let target = pending.first_change();
                    let result = match pending {
                        Pending::Tile(edit) => self.editor.stage_nes_tile_edit(&edit),
                        Pending::Asset(edit) => self.editor.stage_nes_asset_edit(&edit),
                        Pending::Header(edit) => self.editor.stage_nes_header_edit(&edit),
                    };
                    match result {
                        Ok(true) => {
                            if let Err(error) = self.nes_hex(target) {
                                self.notice(format!("NES edit staged. {error}"));
                            } else {
                                self.notice("NES edit staged");
                            }
                            return UiAction::Continue;
                        }
                        Ok(false) => panel.message = "No byte changed".into(),
                        Err(error) => panel.alert = Some(error.to_string()),
                    }
                }
                KeyCode::Esc => {}
                _ => panel.pending = Some(pending),
            }
        } else if key.code == KeyCode::Esc || super::is_control_char(key, 'c') {
            if panel.page == Page::Resources && panel.cursor.focused {
                panel.cursor = ResourceCursor::default();
            } else if panel.page == Page::Tiles
                && let Some(parent) = panel.tile_parent.take()
            {
                panel.page = parent;
                if let Err(error) = panel.reload(&mut self.editor) {
                    panel.alert = Some(error.to_string());
                }
            } else {
                self.run_nes_action(panel, Action::Header);
                return UiAction::Continue;
            }
        } else if let Some(action) = panel.shortcut(key) {
            self.run_nes_action(panel, action);
            return UiAction::Continue;
        }
        self.dialog = Some(Dialog::Nes(Box::new(panel)));
        UiAction::Continue
    }

    fn run_nes_action(&mut self, mut panel: Panel, action: Action) {
        match self.apply_nes_action(&mut panel, action) {
            Ok(true) => return,
            Ok(false) => {}
            Err(error) => panel.alert = Some(error.to_string()),
        }
        self.dialog = Some(Dialog::Nes(Box::new(panel)));
    }

    /// True when another page or the main editor has taken over.
    fn apply_nes_action(&mut self, panel: &mut Panel, action: Action) -> Result<bool, Error> {
        match action {
            Action::Help => {
                panel.help = Some(Help::new(HelpTopic::Nes).with_bindings(&panel.functions()))
            }
            Action::GoHeader => {
                self.dispatch_checked(Command::GotoFileTarget(FileOffset::new(0)))?;
                self.hex_unaligned = false;
                self.show_hex_message = false;
                self.top = 0;
                return Ok(true);
            }
            Action::Header => {
                self.open_analysis(AnalysisPage::Overview);
                if let Some(Dialog::Analysis(parent)) = &mut self.dialog {
                    parent.selected = panel.header_note;
                }
                return Ok(true);
            }
            Action::Background => {
                if panel.background.is_none() {
                    return Err(Error::Unavailable(
                        "No background palette and pattern table declared for this map",
                    ));
                }
                panel.cursor.focused = true;
                panel.cursor.graphic = !panel.cursor.graphic;
            }
            Action::Tiles
                if panel.page == Page::Resources
                    && panel.cursor.focused
                    && panel.background.is_some() =>
            {
                let bg = panel
                    .background
                    .as_ref()
                    .ok_or(Error::Unavailable("No background selected"))?;
                let cell = NametableCell::read(&panel.preview, panel.cursor.x, panel.cursor.y)
                    .ok_or(Error::Unavailable("Select a nametable cell first"))?;
                if panel.cartridge.profile == MapperProfile::Cnrom
                    && panel.cartridge.chr_bank_count() > 1
                    && panel.context.chr != Some(bg.spec.chr_bank)
                {
                    return Err(Error::Unavailable(
                        "Select the declared CNROM bank before following this tile",
                    ));
                }
                panel.tile = u64::from(bg.spec.pattern_table) * 256 + u64::from(cell.tile);
                panel.chr_bank = Some(bg.spec.chr_bank);
                panel.tile_palette = bg.swatches(cell);
                panel.tile_parent = Some(Page::Resources);
                panel.page = Page::Tiles;
                panel.reload(&mut self.editor)?;
            }
            Action::Flags => panel.page = Page::Flags,
            Action::Fields => panel.page = Page::Fields,
            Action::Field(row) => panel.field_row = row,
            Action::EnterValue => panel.choose_field(true)?,
            Action::Edit if panel.page == Page::Fields => panel.choose_field(false)?,
            Action::Banks | Action::Tiles | Action::Resources => {
                if panel.page == Page::Banks
                    && panel.bank_domain == AddressDomain::ChrBank
                    && matches!(action, Action::Tiles)
                    && panel.cartridge.profile != MapperProfile::Cnrom
                {
                    panel.chr_bank = Some(panel.bank);
                }
                panel.tile_parent = (matches!(action, Action::Tiles) && panel.page == Page::Banks)
                    .then_some(Page::Banks);
                panel.page = match action {
                    Action::Banks => Page::Banks,
                    Action::Tiles => Page::Tiles,
                    _ => Page::Resources,
                };
                panel.reload(&mut self.editor)?;
            }
            Action::Edit => {
                if panel.page == Page::Resources {
                    let view = panel
                        .resources
                        .get(panel.selected)
                        .ok_or(Error::Unavailable("Load a profile first"))?;
                    if matches!(view.kind(), AssetKind::RlePairs { .. }) {
                        return Err(Error::Unavailable(
                            "RLE edit unavailable without a qualified inverse",
                        ));
                    }
                    let index = panel.asset_index(false)? as usize;
                    let old = panel
                        .preview
                        .get(index)
                        .ok_or(Error::Unavailable("No byte selected"))?;
                    panel.input = Some((
                        Input::AssetByte,
                        TextField::extension_argument(&format!("{old:02X}")),
                    ));
                } else {
                    panel.page = Page::Fields;
                }
            }
            Action::Load => panel.input = Some((Input::Profile, TextField::path())),
            Action::Store => {
                let resource = panel
                    .resources
                    .get(panel.selected)
                    .filter(|_| !panel.preview.is_empty())
                    .ok_or(Error::Unavailable("No resource to export"))?;
                // Never let an untrusted profile name select a directory.
                let name = format!("NES_{:08X}.bin", resource.source().offset.get());
                let field = TextField::prefilled_path(&name).map_err(Error::Unavailable)?;
                panel.input = Some((Input::Store, field));
            }
            Action::Reset | Action::DecodeReset | Action::Vector(_) => {
                let index = if let Action::Vector(n) = action { n } else { 1 };
                let vector = panel
                    .cartridge
                    .vector_entries(panel.context)
                    .get(index)
                    .copied()
                    .flatten()
                    .ok_or(Error::Unavailable("Vector bytes are unavailable"))?;
                let target = vector.target.file.ok_or(Error::Unavailable(
                    "Vector target is unresolved for this bank context",
                ))?;
                self.dispatch_checked(Command::GotoFileTarget(target))?;
                self.editor.set_nes_cpu_window(vector.address);
                if matches!(action, Action::DecodeReset) {
                    self.dispatch_checked(Command::SetMode(ViewMode::Code))?;
                }
                self.hex_unaligned = self.editor.mode() == ViewMode::Hex;
                self.top = target.get();
                return Ok(true);
            }
            Action::SelectBank(domain) => {
                let (current, count) = if domain == AddressDomain::PrgBank {
                    (panel.context.prg, panel.cartridge.prg_bank_count())
                } else {
                    (panel.context.chr, panel.cartridge.chr_bank_count())
                };
                let next = current.map_or(0, |bank| (bank + 1) % count.max(1));
                panel.select_bank(&mut self.editor, domain, next)?;
            }
            Action::Move(code) => {
                panel.move_cursor(&mut self.editor, code, self.viewport_area.width)?
            }
            Action::Mark => {
                let range = panel
                    .source()
                    .ok_or(Error::Unavailable("No physical bytes to mark"))?;
                self.dispatch_checked(Command::SetMode(ViewMode::Hex))?;
                self.dispatch_checked(Command::SelectFileBlock(range))?;
                self.top = range.offset.get();
                return Ok(true);
            }
            Action::Source | Action::Attribute => {
                let target = panel.source_byte(matches!(action, Action::Attribute))?;
                return self.nes_hex(target);
            }
            Action::Plane(high) => {
                let (offset, _) = panel
                    .tile_cache
                    .ok_or(Error::Unavailable("No CHR tile selected"))?;
                let pixel = Tile::pixel_source(offset, panel.x, panel.y)
                    .ok_or(Error::Unavailable("No physical pixel backing"))?;
                return self.nes_hex(if high { pixel.high } else { pixel.low });
            }
            Action::Paint(color) => {
                let bank = panel
                    .chr_bank
                    .ok_or(Error::Unavailable("Select a CNROM CHR bank first"))?;
                panel.pending = Some(Pending::Tile(TileEdit::preview(
                    self.editor.document_mut(),
                    &panel.cartridge,
                    bank,
                    panel.tile,
                    panel.x,
                    panel.y,
                    color,
                )?));
            }
            Action::Follow => return self.nes_follow(panel),
        }
        Ok(false)
    }

    pub(super) fn nes_hex(&mut self, target: FileOffset) -> Result<bool, Error> {
        self.dispatch_checked(Command::GotoFileTarget(target))?;
        self.dispatch_checked(Command::SetMode(ViewMode::Hex))?;
        self.top = target.get();
        Ok(true)
    }

    fn nes_follow(&mut self, panel: &mut Panel) -> Result<bool, Error> {
        match panel.page {
            Page::Fields if header::field(panel.field_row, &panel.cartridge).is_some() => {
                panel.choose_field(false)?;
            }
            Page::Banks
                if panel.bank_domain == AddressDomain::PrgBank
                    && panel.cartridge.profile == MapperProfile::Uxrom =>
            {
                panel.select_bank(&mut self.editor, panel.bank_domain, panel.bank)?;
            }
            Page::Banks if panel.bank_domain == AddressDomain::ChrBank => {
                if panel.cartridge.profile == MapperProfile::Cnrom {
                    panel.select_bank(&mut self.editor, panel.bank_domain, panel.bank)?;
                }
                panel.chr_bank = Some(panel.bank);
                panel.tile_parent = Some(Page::Banks);
                panel.page = Page::Tiles;
                panel.tile = 0;
                panel.reload(&mut self.editor)?;
            }
            Page::Resources
                if !panel.cursor.focused
                    && panel.resources.get(panel.selected).is_some_and(|view| {
                        matches!(
                            view.kind(),
                            AssetKind::Nametable
                                | AssetKind::PointerTable { .. }
                                | AssetKind::RlePairs { .. }
                                | AssetKind::Palette
                                | AssetKind::Text { .. }
                        )
                    }) =>
            {
                panel.cursor.focused = true;
            }
            Page::Resources if panel.cursor.focused && !panel.pointers.is_empty() => {
                let table = panel.resources[panel.selected].name();
                let id = format!("nes.pointer.{table}.{}", panel.cursor.index);
                let snapshot = self.editor.nes_snapshot()?;
                let target = snapshot.resolve(&self.editor, &id, true)?;
                self.editor
                    .set_nes_cpu_window(panel.pointers[panel.cursor.index].address as u16);
                return self.nes_hex(target.offset);
            }
            _ => return self.nes_hex(panel.source_byte(false)?),
        }
        Ok(false)
    }
}

impl Ui<hiewbie::file::FileSource> {
    pub(super) fn save_nes_resource(&mut self, path: &std::path::Path) {
        let Some(Dialog::Nes(panel)) = &mut self.dialog else {
            return;
        };
        if !matches!(panel.input, Some((Input::Store, _)))
            || panel.resources.get(panel.selected).is_none()
        {
            return;
        }
        if !panel.is_current(&self.editor) {
            panel.alert = Some("NES view is stale. Reopen the profile".into());
            return;
        }
        // Never reinterpret decoded bytes as a source patch, or overwrite the open ROM.
        match hiewbie::file::write_new_file(self.editor.document().source(), path, &panel.preview) {
            Ok(()) => {
                panel.input = None;
                let kind = if panel.decoded_resource() {
                    "decoded"
                } else {
                    "raw"
                };
                panel.message = format!("Exported {} {kind} bytes", panel.preview.len());
            }
            Err(error) => panel.alert = Some(super::escaped_text(&error.to_string())),
        }
    }
}
