//! Native NES pages. Instructions always open in the editor's Code viewport.

use hiewbie_core::formats::nes::{
    AddressDomain, AssetByteEdit, AssetKind, AssetProfile, AssetView, BackgroundPreview,
    BankContext, Cartridge, HeaderEdit, HeaderEditField, MapperProfile, Mapping, NametableCell,
    Tile, TileEdit,
};
use hiewbie_core::formats::{FileRange, StructureKind, StructureRecord};
use hiewbie_core::{ByteSource, Editor, Error, FileOffset, ViewMode};

use super::field::TextField;
use super::modal_keys::{self, Binding};
use super::{
    AnalysisPage, Command, Dialog, Help, HelpTopic, KeyCode, KeyEvent, KeyModifiers, Ui, UiAction,
};

mod render;
pub(super) use render::{render_fields, render_header, render_structures};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    Banks,
    Tiles,
    Resources,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Banks,
    Tiles,
    Resources,
    Reset,
    Vector(usize),
    Header,
    Help,
    Edit,
    Load,
    SaveDecoded,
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
    SaveDecoded,
    AssetByte,
    Header,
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

pub(super) struct Panel {
    cartridge: Cartridge,
    context: BankContext,
    page: Page,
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
    pub(super) help: Option<Help>,
}

impl Panel {
    pub(super) fn paste_limit(&self) -> Option<usize> {
        if self.help.is_some() {
            return None;
        }
        self.input.as_ref().map(|(_, input)| input.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some((_, field)) = &mut self.input
            && let Err(error) = field.paste(data)
        {
            self.message = error.into();
        }
    }

    fn new<S: ByteSource>(editor: &mut Editor<S>) -> Result<Self, Error> {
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
            page: Page::Banks,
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
            help: None,
        };
        if let Err(error) = panel.refresh_views(editor) {
            panel.message = error.to_string();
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
            Page::Banks => {}
            Page::Tiles => {
                self.tile_cache = None;
                if let Some(bank) = self.chr_bank
                    && self.cartridge.chr.declared > 0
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

    fn functions(&self) -> Vec<Binding<Action>> {
        use Action::*;
        let mut keys = vec![Binding::help_key(Help).documented("Show NES cartridge keys")];
        if self.pending.is_some() || self.input.is_some() {
            return keys;
        }
        let source = self.source().is_some();
        keys.push(
            Binding::new(2, "Mark", Mark)
                .documented("Mark the full source range in Hex for block export")
                .disabled_if(!source, "No physical bytes to mark"),
        );
        if self.decoded_resource() {
            keys.push(
                Binding::new(3, "Save", SaveDecoded)
                    .documented("Export decoded bytes to a new file"),
            );
        } else if self.page != Page::Tiles {
            keys.push(
                Binding::new(3, "Edit", Edit)
                    .documented("Review a header field or resource byte")
                    .disabled_if(
                        self.page == Page::Resources && self.resources.is_empty(),
                        "Load an asset profile first",
                    ),
            );
        }
        keys.push(
            Binding::new(4, "Bytes", Source)
                .documented("Go to the selected source in Hex")
                .disabled_if(!source, "No physical source selected"),
        );
        keys.push(Binding::new(5, "Entry", Reset).documented("Open the RESET target in Code"));
        keys.push(Binding::new(6, "Banks", Banks).documented("Browse physical PRG and CHR banks"));
        keys.push(Binding::new(7, "Tiles", Tiles).documented("Preview CHR tiles"));
        keys.push(Binding::new(8, "Header", Header).documented("Return to the cartridge header"));
        keys.push(Binding::new(9, "Assets", Resources).documented("Inspect declared resources"));
        if self.page == Page::Resources {
            keys.push(Binding::new(10, "Load", Load).documented("Load an explicit asset profile"));
        }
        keys
    }

    fn shortcut(&self, key: KeyEvent) -> Option<Action> {
        use Action::*;
        if !matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            return None;
        }
        Some(match key.code {
            KeyCode::Tab => match self.page {
                Page::Banks => Tiles,
                Page::Tiles => Resources,
                Page::Resources => Banks,
            },
            KeyCode::Char('d' | 'D') => Reset,
            KeyCode::Char('t' | 'T') => Tiles,
            KeyCode::Char('r' | 'R') => Resources,
            KeyCode::Char('p' | 'P') => SelectBank(AddressDomain::PrgBank),
            KeyCode::Char('c' | 'C') => SelectBank(AddressDomain::ChrBank),
            KeyCode::Char('l' | 'L') if self.page == Page::Resources => Load,
            KeyCode::Char('e' | 'E') if self.page != Page::Tiles => Edit,
            KeyCode::Char('s' | 'S') if self.decoded_resource() => SaveDecoded,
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
            Page::Banks => self.cartridge.bank_range(self.bank_domain, self.bank),
            Page::Tiles => self
                .tile_cache
                .map(|(offset, _)| FileRange { offset, len: 16 }),
            Page::Resources => self.resources.get(self.selected).map(AssetView::source),
        }
    }

    fn source_byte(&self, attribute: bool) -> Result<FileOffset, Error> {
        if self.page == Page::Resources
            && self.cursor.focused
            && let Some(view) = self.resources.get(self.selected)
        {
            let (x, y) = (u64::from(self.cursor.x), u64::from(self.cursor.y));
            let index = match view.kind() {
                AssetKind::Nametable if attribute => 960 + (y / 4) * 8 + x / 4,
                AssetKind::Nametable => y * 32 + x,
                AssetKind::PointerTable { .. } if !attribute => self.cursor.index as u64 * 2,
                AssetKind::Text { .. } if !attribute => self.cursor.index as u64 * 60,
                AssetKind::RlePairs { .. } if !attribute => 0,
                _ => return Err(Error::Unavailable("Select a nametable cell first")),
            };
            return view.byte_offset(index);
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
                    .unwrap_or(0);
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
                if self.decoded_resource()
                    || self
                        .resources
                        .get(self.selected)
                        .is_some_and(|v| matches!(v.kind(), AssetKind::Text { .. })) =>
            {
                let width = if self.decoded_resource() { 16 } else { 60 };
                self.cursor.index = advance(
                    self.cursor.index as u64,
                    self.preview.len().div_ceil(width) as u64,
                ) as usize;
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
            Input::SaveDecoded => {
                return Err(Error::Unavailable("Use the native file export prompt"));
            }
            Input::Profile => {
                let profile = crate::nes_output::load_profile(std::path::Path::new(text))
                    .map_err(|error| Error::Analysis(error.to_string()))?;
                editor.set_nes_profile(profile)?;
                self.selected = 0;
                self.cursor = ResourceCursor::default();
                self.refresh_views(editor)?;
                self.message = format!("Loaded {} declared resources", self.resources.len());
            }
            Input::AssetByte => {
                let (index, value) = text
                    .split_once('=')
                    .ok_or(Error::Unavailable("Use decimal index=HH"))?;
                let index = index
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| Error::Unavailable("Invalid byte index"))?;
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
            Input::Header => {
                let (field, value) = text
                    .split_once('=')
                    .ok_or(Error::Unavailable("Use M=0/1, B=0/1 or T=0..3"))?;
                let field = match field.trim().to_ascii_uppercase().as_str() {
                    "M" => HeaderEditField::Mirroring,
                    "B" => HeaderEditField::Battery,
                    "T" => HeaderEditField::Timing,
                    _ => {
                        return Err(Error::Unavailable(
                            "Unsupported header field. Layout changes are unavailable",
                        ));
                    }
                };
                let value = value
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| Error::Unavailable("Invalid header value"))?;
                self.pending = Some(Pending::Header(HeaderEdit::preview(
                    editor.document_mut(),
                    &self.cartridge,
                    field,
                    value,
                )?));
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
    pub(super) fn open_nes_action(&mut self, action: Action) {
        match Panel::new(&mut self.editor) {
            Ok(panel) => self.run_nes_action(panel, action),
            Err(error) => self.notice(error.to_string()),
        }
    }

    pub(super) fn nes_key(&mut self, mut panel: Panel, key: KeyEvent) -> UiAction {
        if !panel.is_current(&self.editor) {
            if key.code != KeyCode::Esc {
                panel.message = "NES view is stale. Press Esc and reopen the header".into();
                panel.pending = None;
                panel.input = None;
                self.dialog = Some(Dialog::Nes(Box::new(panel)));
            }
            return UiAction::Continue;
        }
        let Some(key) = Help::route_key(&mut panel.help, key) else {
            self.dialog = Some(Dialog::Nes(Box::new(panel)));
            return UiAction::Continue;
        };
        panel.message.clear();
        if let Some(result) = modal_keys::action(&panel.functions(), key) {
            match result {
                Ok(action) => {
                    self.run_nes_action(panel, action);
                    return UiAction::Continue;
                }
                Err(message) => panel.message = message.into(),
            }
        } else if let Some((kind, mut field)) = panel.input.take() {
            match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter if matches!(kind, Input::SaveDecoded) => {
                    let path = std::path::PathBuf::from(field.text());
                    panel.input = Some((kind, field));
                    self.dialog = Some(Dialog::Nes(Box::new(panel)));
                    return UiAction::SaveNesDecoded(path);
                }
                KeyCode::Enter => {
                    if let Err(error) = panel.finish_input(&mut self.editor, kind, &field.text()) {
                        panel.message = error.to_string();
                    }
                }
                _ => {
                    if let Err(error) = field.edit(key) {
                        panel.message = error.into();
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
                                self.notice("NES edit staged. F9 saves the pending bytes");
                            }
                            return UiAction::Continue;
                        }
                        Ok(false) => panel.message = "No byte changed".into(),
                        Err(error) => panel.message = error.to_string(),
                    }
                }
                KeyCode::Esc => panel.message = "Edit review canceled".into(),
                _ => panel.pending = Some(pending),
            }
        } else if key.code == KeyCode::Esc || super::is_control_char(key, 'c') {
            if panel.page != Page::Resources || !panel.cursor.focused {
                return UiAction::Continue;
            }
            panel.cursor.focused = false;
            panel.cursor.graphic = false;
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
            Err(error) => panel.message = error.to_string(),
        }
        self.dialog = Some(Dialog::Nes(Box::new(panel)));
    }

    /// True when another page or the main editor has taken over.
    fn apply_nes_action(&mut self, panel: &mut Panel, action: Action) -> Result<bool, Error> {
        match action {
            Action::Help => {
                panel.help = Some(Help::new(HelpTopic::Nes).with_bindings(&panel.functions()))
            }
            Action::Header => {
                self.open_analysis(AnalysisPage::Overview);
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
                panel.page = Page::Tiles;
                panel.reload(&mut self.editor)?;
            }
            Action::Banks | Action::Tiles | Action::Resources => {
                if panel.page == Page::Banks
                    && panel.bank_domain == AddressDomain::ChrBank
                    && matches!(action, Action::Tiles)
                    && panel.cartridge.profile != MapperProfile::Cnrom
                {
                    panel.chr_bank = Some(panel.bank);
                }
                panel.page = match action {
                    Action::Banks => Page::Banks,
                    Action::Tiles => Page::Tiles,
                    _ => Page::Resources,
                };
                panel.reload(&mut self.editor)?;
            }
            Action::Edit => {
                let kind = if panel.page == Page::Resources {
                    let view = panel
                        .resources
                        .get(panel.selected)
                        .ok_or(Error::Unavailable("Load a profile first"))?;
                    if matches!(view.kind(), AssetKind::RlePairs { .. }) {
                        return Err(Error::Unavailable(
                            "RLE edit unavailable without a qualified inverse",
                        ));
                    }
                    Input::AssetByte
                } else {
                    Input::Header
                };
                panel.input = Some((kind, TextField::filter("")));
            }
            Action::Load => panel.input = Some((Input::Profile, TextField::path())),
            Action::SaveDecoded => panel.input = Some((Input::SaveDecoded, TextField::path())),
            Action::Reset | Action::Vector(_) => {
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
                self.dispatch_checked(Command::SetMode(ViewMode::Code))?;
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
            Action::Move(code) => panel.move_cursor(&mut self.editor, code)?,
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
    pub(super) fn save_nes_decoded(&mut self, path: &std::path::Path) {
        let Some(Dialog::Nes(panel)) = &mut self.dialog else {
            return;
        };
        if !matches!(panel.input, Some((Input::SaveDecoded, _))) || !panel.decoded_resource() {
            return;
        }
        if !panel.is_current(&self.editor) {
            panel.message = "NES view is stale. Reopen the profile".into();
            return;
        }
        // Never reinterpret decoded bytes as a source patch, or overwrite the open ROM.
        match hiewbie::file::write_new_file(self.editor.document().source(), path, &panel.preview) {
            Ok(()) => {
                panel.input = None;
                panel.message = format!("Exported {} decoded bytes", panel.preview.len());
            }
            Err(error) => panel.message = super::escaped_text(&error.to_string()),
        }
    }
}
