//! The F8 screens of a cartridge: the state between two keys and what a key
//! does. `pages` draws them.
//!
//! The editor calls the plugin once per key. Every call reads the cartridge
//! again, so a page never shows bytes or banks that have changed since.

use crate::Source;
use crate::cartridge::{Banks, Cartridge, Domain, Image, MapperProfile, Range};
use crate::chr::{TILE_BYTES, TILES, Tile, TileEdit};
use crate::header::{self, Field, HeaderEdit};
use crate::map;
use crate::profile::{Asset, AssetKind, NametableCell, Profile, Rgb, attribute_index};
use crate::screen::{Action, Mode, Prompt, PromptKind};

mod pages;

/// Numbers that come back with the answers of the prompts.
const PROMPT_PROFILE: u16 = 1;
const PROMPT_STORE: u16 = 2;
const PROMPT_ASSET_BYTE: u16 = 3;
const PROMPT_HEADER: u16 = 4;

/// The width that shows F9 to F12 on the key bar.
const WIDE_BAR: u16 = 96;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Page {
    #[default]
    Header,
    Flags,
    Fields,
    Banks,
    Tiles,
    Resources,
    Structures,
}

/// What the user did, as the editor reports it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Key {
    /// The editor needs the windows again.
    Redraw,
    Enter,
    Tab,
    Escape,
    Char(char),
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Function(u8),
    Select(usize),
    Open(usize),
    Answer(u16, Vec<u8>),
    Stored(u16),
}

/// What the editor shows around the screen.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub columns: u16,
    pub rows: u16,
    pub cursor: u64,
    /// The bank that the user selected in the slot of the address map.
    pub bank: Option<u64>,
}

/// A command of a function key or a letter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Do {
    Flags,
    Fields,
    GoHeader,
    Entry,
    Decode,
    Vector(usize),
    Banks,
    Tiles,
    Resources,
    Structures,
    Header,
    Edit,
    EnterValue,
    Field(usize),
    Load,
    Store,
    Mark,
    Source,
    RecordSource,
    SelectBank(Domain),
    Move(Move),
    Paint(u8),
    Plane(bool),
    Attribute,
    Background,
    Follow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Move {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    /// `[` and `]`, which step through tiles and decoded rows.
    Back,
    Forward,
}

impl Move {
    /// The new position in a list of `count` rows.
    const fn advance(self, value: u64, count: u64) -> u64 {
        const PAGE: u64 = 8;
        let last = count.saturating_sub(1);
        let next = match self {
            Self::Up | Self::Back => value.saturating_sub(1),
            Self::Down | Self::Forward => value.saturating_add(1),
            Self::PageUp => value.saturating_sub(PAGE),
            Self::PageDown => value.saturating_add(PAGE),
            Self::Home => 0,
            Self::End => last,
            Self::Left | Self::Right => value,
        };
        if next > last { last } else { next }
    }

    const fn advance_index(self, value: usize, count: usize) -> usize {
        self.advance(value as u64, count as u64) as usize
    }
}

struct FunctionKey {
    slot: u8,
    label: &'static str,
    description: &'static str,
    /// Why it does nothing now.
    reason: Option<&'static str>,
    action: Do,
}

impl FunctionKey {
    const fn new(slot: u8, label: &'static str, description: &'static str, action: Do) -> Self {
        Self {
            slot,
            label,
            description,
            reason: None,
            action,
        }
    }

    const fn unless(mut self, disabled: bool, reason: &'static str) -> Self {
        if disabled && self.reason.is_none() {
            self.reason = Some(reason);
        }
        self
    }
}

/// The cursor inside a resource.
#[derive(Clone, Copy, Debug, Default)]
struct ResourceCursor {
    /// The resource is open; otherwise the list has the keyboard.
    focused: bool,
    /// The rendered background instead of the cells of a nametable.
    graphic: bool,
    x: u8,
    y: u8,
    index: usize,
}

/// The colors of a tile that the user opened from a background.
struct TileColors {
    colors: [Rgb; 4],
    palette: String,
    source: u64,
}

/// Bytes to write after the user's review.
struct Proposal {
    changes: Vec<(u64, u8)>,
    review: [String; 2],
    first_change: u64,
}

/// What a key does besides changing the state.
#[derive(Default)]
struct Effects {
    message: Option<String>,
    alert: Option<String>,
    prompt: Option<Prompt>,
    proposal: Option<Proposal>,
    /// The tile as the proposal would leave it.
    tile: Option<Tile>,
    action: Option<Action>,
    derived: Vec<u8>,
}

impl From<Action> for Effects {
    fn from(action: Action) -> Self {
        Self {
            action: Some(action),
            ..Self::default()
        }
    }
}

impl From<Prompt> for Effects {
    fn from(prompt: Prompt) -> Self {
        Self {
            prompt: Some(prompt),
            ..Self::default()
        }
    }
}

impl From<Proposal> for Effects {
    fn from(proposal: Proposal) -> Self {
        Self {
            proposal: Some(proposal),
            ..Self::default()
        }
    }
}

type Outcome = Result<Effects, String>;

/// The answer to one call: the records of the screen, and the data that a
/// store prompt writes.
#[derive(Debug, Default)]
pub struct Reply {
    pub text: String,
    pub derived: Vec<u8>,
}

/// What one call works on.
struct Call<'a> {
    source: &'a mut dyn Source,
    image: Image,
    banks: Banks,
    view: View,
    /// The resources of the loaded profile.
    assets: Vec<Asset>,
}

impl Call<'_> {
    fn cartridge(&self) -> &Cartridge {
        &self.image.cartridge
    }
}

#[derive(Default)]
pub struct Panel {
    page: Page,
    /// Where Esc in the tile page returns.
    tile_parent: Option<Page>,
    note: usize,
    structure: usize,
    row: usize,
    /// An open list of values with its selection.
    choice: Option<(Field, usize)>,
    domain: Option<Domain>,
    bank: u64,
    /// The pattern bank of a board that does not switch it.
    chr_bank: u64,
    tile: u64,
    x: u8,
    y: u8,
    tile_colors: Option<TileColors>,
    /// The profile that the user loaded, if it matches this cartridge.
    profile: Option<Profile>,
    /// The file of the profile, when the last call accepted one.
    accepted: Option<Vec<u8>>,
    asset: usize,
    cursor: ResourceCursor,
}

/// The bytes of one row of a resource. An offset and its space take six
/// columns before text and five before pairs of hex digits.
fn stride(kind: &AssetKind, columns: usize) -> usize {
    if matches!(kind, AssetKind::Text { .. }) {
        columns.saturating_sub(6).clamp(1, 60)
    } else {
        (columns.saturating_sub(5) / 3).clamp(1, 16)
    }
}

/// How many bytes the user sees of a resource.
const fn shown_len(kind: &AssetKind) -> usize {
    match kind {
        AssetKind::Nametable => 1024,
        AssetKind::Palette => 32,
        AssetKind::PointerTable { entries } => *entries as usize * 2,
        AssetKind::Text { length } => *length as usize,
        AssetKind::RlePairs { decoded_length, .. } => *decoded_length as usize,
    }
}

const CELL_NEEDED: &str = "Select a nametable cell first";
const NO_SOURCE: &str = "No physical source selected";

impl Panel {
    /// The file of the profile that this call accepted. The index command
    /// runs in another instance and gets it from the module's private data.
    pub fn take_accepted(&mut self) -> Option<Vec<u8>> {
        self.accepted.take()
    }

    /// F8: show the header of the cartridge.
    pub fn open(&mut self, source: &mut dyn Source, view: View) -> Reply {
        self.call(source, view, |panel, _| {
            panel.page = Page::Header;
            panel.choice = None;
            panel.note = 0;
            Ok(Effects::default())
        })
    }

    pub fn press(&mut self, source: &mut dyn Source, view: View, key: Key) -> Reply {
        self.call(source, view, |panel, call| panel.handle(call, key))
    }

    fn call(
        &mut self,
        source: &mut dyn Source,
        view: View,
        run: impl FnOnce(&mut Self, &mut Call<'_>) -> Outcome,
    ) -> Reply {
        let image = match Image::read(source) {
            Ok(image) => image,
            Err(error) => {
                return Reply {
                    text: format!("A close\nN {error}\n"),
                    ..Reply::default()
                };
            }
        };
        // A profile whose marker or layout changed describes nothing here.
        let assets = self
            .profile
            .as_ref()
            .map(|profile| profile.resolve(source, &image.cartridge));
        let assets = match assets {
            Some(Ok(assets)) => assets,
            Some(Err(_)) => {
                self.profile = None;
                Vec::new()
            }
            None => Vec::new(),
        };
        self.asset = self.asset.min(assets.len().saturating_sub(1));
        let mut call = Call {
            source,
            banks: map::banks(&image.cartridge, view.bank),
            image,
            view,
            assets,
        };
        let effects = run(self, &mut call).unwrap_or_else(|alert| Effects {
            alert: Some(alert),
            ..Effects::default()
        });
        self.draw(&mut call, effects)
    }

    fn domain(&self) -> Domain {
        self.domain.unwrap_or(Domain::Prg)
    }

    /// Start a page of the header at the bytes under the editor's cursor.
    fn select_from_cursor(&mut self, call: &Call<'_>) {
        let cartridge = call.cartridge();
        let inside = |domain: Domain| {
            let section = cartridge.section(domain);
            call.view
                .cursor
                .checked_sub(section.start)
                .filter(|at| *at < section.available)
        };
        let unit = Domain::Chr.unit();
        let in_chr = inside(Domain::Chr);
        self.chr_bank = in_chr.unwrap_or(0) / unit;
        self.tile = in_chr.unwrap_or(0) % unit / TILE_BYTES;
        (self.domain, self.bank) = if in_chr.is_some() {
            (Some(Domain::Chr), self.chr_bank)
        } else {
            let bank = inside(Domain::Prg)
                .map(|at| at / Domain::Prg.unit())
                .or(call.banks.prg)
                .unwrap_or(0);
            (Some(Domain::Prg), bank)
        };
        (self.x, self.y) = (0, 0);
        self.tile_parent = None;
        self.tile_colors = None;
        self.choice = None;
        self.row = 0;
        self.structure = 0;
        self.asset = 0;
        self.cursor = ResourceCursor::default();
    }

    /// The physical bank of the tile page. `None` while the board switches
    /// it and the user has selected none.
    fn tile_bank(&self, call: &Call<'_>) -> Option<u64> {
        if call.cartridge().switchable() == Some(Domain::Chr) {
            call.banks.chr
        } else {
            Some(self.chr_bank)
        }
    }

    fn tile_offset(&self, call: &Call<'_>) -> Option<u64> {
        call.cartridge()
            .bank_range(Domain::Chr, self.tile_bank(call)?)
            .map(|range| range.offset + self.tile * TILE_BYTES)
    }

    fn asset<'a>(&self, call: &'a Call<'_>) -> Option<&'a Asset> {
        call.assets.get(self.asset)
    }

    /// The columns of the resource window's body.
    fn resource_columns(call: &Call<'_>) -> usize {
        usize::from(call.view.columns.min(pages::RESOURCE_COLUMNS)).saturating_sub(8)
    }

    fn functions(&self, call: &Call<'_>) -> Vec<FunctionKey> {
        let key = FunctionKey::new;
        if self.choice.is_some() {
            return Vec::new();
        }
        let source = self.source(call).is_some();
        let bytes = "Go to the selected source in Hex";
        let entry = key(5, "Entry", "Go to RESET in the current mode", Do::Entry);
        let to_header = key(8, "Header", "Return to the cartridge header", Do::Header);
        let mark = key(
            2,
            "Mark",
            "Mark the full source range in Hex for block export",
            Do::Mark,
        )
        .unless(!source, "No physical bytes to mark");
        let banks = key(6, "Banks", "Browse physical PRG and CHR banks", Do::Banks);
        let tiles = key(7, "Tiles", "Preview CHR tiles", Do::Tiles);
        let assets = key(9, "Assets", "Inspect declared resources", Do::Resources);
        match self.page {
            Page::Flags => Vec::new(),
            Page::Structures => vec![to_header],
            Page::Header => {
                // F12 is outside the visible bar at 80 columns. F9 works on
                // wide screens too, without the same label twice.
                let assets = if call.view.columns < WIDE_BAR {
                    "Assets"
                } else {
                    ""
                };
                vec![
                    key(2, "Flags", "Show the cartridge flags", Do::Flags),
                    key(
                        3,
                        "Edit",
                        "Inspect header bytes and review individual fields",
                        Do::Fields,
                    ),
                    key(
                        4,
                        "GoHdr",
                        "Go to the cartridge signature in the current mode",
                        Do::GoHeader,
                    ),
                    entry,
                    key(
                        6,
                        "Banks",
                        "Inspect physical banks and CPU or PPU windows",
                        Do::Banks,
                    ),
                    key(7, "Tiles", "Browse CHR-ROM tiles", Do::Tiles),
                    key(
                        9,
                        assets,
                        "Browse the resource list or load a profile",
                        Do::Resources,
                    ),
                    key(
                        10,
                        "Dir",
                        "Browse cartridge records and vector sources",
                        Do::Structures,
                    ),
                    key(
                        12,
                        "Resour",
                        "Open resources with the PE resource key",
                        Do::Resources,
                    ),
                ]
            }
            Page::Fields => vec![
                key(3, "Edit", "Choose a value for the selected field", Do::Edit).unless(
                    header::field(self.row, call.cartridge()).is_none(),
                    "This byte is for inspection only",
                ),
                key(4, "Bytes", "Open the selected byte in Hex", Do::Source),
            ],
            Page::Banks | Page::Tiles => {
                let mut keys = vec![
                    mark,
                    key(4, "Bytes", bytes, Do::Source).unless(!source, NO_SOURCE),
                    entry,
                ];
                keys.push(if self.page == Page::Banks {
                    tiles
                } else {
                    banks
                });
                keys.extend([to_header, assets]);
                keys
            }
            Page::Resources => {
                let encoded = self.asset(call).is_some_and(Asset::is_encoded);
                vec![
                    mark,
                    key(3, "Edit", "Review the selected source byte", Do::Edit)
                        .unless(!source, "Load a profile first")
                        .unless(encoded, "No inverse for this transformation"),
                    key(4, "Bytes", bytes, Do::Source).unless(!source, NO_SOURCE),
                    entry,
                    banks,
                    tiles,
                    to_header,
                    key(
                        9,
                        "Store",
                        "Write the resource or decoded output to a new file",
                        Do::Store,
                    )
                    .unless(!source, "No resource to export"),
                    key(10, "Load", "Load an explicit asset profile", Do::Load),
                ]
            }
        }
    }

    fn handle(&mut self, call: &mut Call<'_>, key: Key) -> Outcome {
        let key = match key {
            Key::Redraw => return Ok(Effects::default()),
            Key::Answer(id, answer) => return self.answer(call, id, &answer),
            Key::Stored(_) => return self.stored(call),
            Key::Select(item) => {
                self.select(call, item);
                return Ok(Effects::default());
            }
            Key::Open(item) => {
                if !self.select(call, item) {
                    return Ok(Effects::default());
                }
                Key::Enter
            }
            key => key,
        };
        if let Some((field, selected)) = self.choice.take() {
            return self.choice_key(call, field, selected, &key);
        }
        if self.page == Page::Flags {
            self.page = Page::Header;
            return Ok(Effects::default());
        }
        let action = match key {
            Key::Escape => return Ok(self.leave()),
            Key::Function(slot) => self
                .functions(call)
                .into_iter()
                .find(|key| key.slot == slot && key.reason.is_none())
                .map(|key| key.action),
            key => self.shortcut(call, &key),
        };
        action.map_or_else(
            || Ok(Effects::default()),
            |action| self.perform(call, action),
        )
    }

    /// Esc: back to where the page was opened.
    fn leave(&mut self) -> Effects {
        match self.page {
            Page::Header => return Action::Close.into(),
            Page::Resources if self.cursor.focused => self.cursor = ResourceCursor::default(),
            Page::Tiles => self.page = self.tile_parent.take().unwrap_or_default(),
            _ => self.page = Page::Header,
        }
        Effects::default()
    }

    /// A click on a row of the front window.
    fn select(&mut self, call: &Call<'_>, item: usize) -> bool {
        if let Some((field, selected)) = &mut self.choice {
            let known = item < field.options().len();
            if known {
                *selected = item;
            }
            return known;
        }
        match self.page {
            Page::Fields if item < header::ROWS => self.row = item,
            Page::Structures if item < call.image.structures.len() => self.structure = item,
            Page::Banks if (item as u64) < call.cartridge().bank_count(self.domain()) => {
                self.bank = item as u64;
            }
            Page::Resources if self.cursor.focused => match self.asset(call).map(|a| &a.kind) {
                Some(AssetKind::PointerTable { entries }) if item < usize::from(*entries) => {
                    self.cursor.index = item;
                }
                _ => return false,
            },
            Page::Resources if item < call.assets.len() => {
                if self.asset != item {
                    self.asset = item;
                    self.cursor = ResourceCursor::default();
                }
            }
            _ => return false,
        }
        true
    }

    fn choice_key(&mut self, call: &Call<'_>, field: Field, selected: usize, key: &Key) -> Outcome {
        let count = field.options().len();
        let selected = match key {
            Key::Escape => return Ok(Effects::default()),
            Key::Enter => return Self::review_field(call, field, selected as u8),
            Key::Up => Move::Up.advance_index(selected, count),
            Key::Down => Move::Down.advance_index(selected, count),
            Key::Home => 0,
            Key::End => count - 1,
            _ => selected,
        };
        self.choice = Some((field, selected));
        Ok(Effects::default())
    }

    fn shortcut(&self, call: &Call<'_>, key: &Key) -> Option<Do> {
        let letter = match key {
            Key::Char(character) => character.to_ascii_uppercase(),
            _ => '\0',
        };
        let digit = letter.to_digit(4).map(|digit| digit as u8);
        let step = match key {
            Key::Up => Some(Move::Up),
            Key::Down => Some(Move::Down),
            Key::Left => Some(Move::Left),
            Key::Right => Some(Move::Right),
            Key::PageUp => Some(Move::PageUp),
            Key::PageDown => Some(Move::PageDown),
            Key::Home => Some(Move::Home),
            Key::End => Some(Move::End),
            Key::Char('[') => Some(Move::Back),
            Key::Char(']') => Some(Move::Forward),
            _ => None,
        };
        if let Some(step) = step {
            return Some(Do::Move(step));
        }
        let vector = digit
            .filter(|digit| *digit > 0)
            .map(|digit| Do::Vector(usize::from(digit) - 1));
        match (self.page, letter, key) {
            (Page::Header, _, Key::Enter) => return Some(Do::Entry),
            (Page::Header, 'C', _) => return Some(Do::Banks),
            (Page::Header, 'D', _) => return Some(Do::Decode),
            (Page::Header, 'R', _) => return Some(Do::Resources),
            (Page::Header, ..) => return vector,
            (Page::Structures, _, Key::Enter) => return Some(Do::Follow),
            (Page::Structures, 'R', _) => return Some(Do::RecordSource),
            (Page::Structures, ..) => return None,
            (Page::Fields, 'M', _) => return Some(Do::Field(header::MIRROR)),
            (Page::Fields, 'B', _) => return Some(Do::Field(header::BATTERY)),
            (Page::Fields, 'T', _) => return Some(Do::Field(header::TIMING)),
            (Page::Fields, '=', _) | (Page::Fields, _, Key::Tab) => return Some(Do::EnterValue),
            (Page::Banks, _, Key::Tab) => return Some(Do::Tiles),
            (Page::Tiles, _, Key::Tab) => return Some(Do::Resources),
            (Page::Resources, _, Key::Tab) => return Some(Do::Banks),
            (Page::Banks, 'E', _) => return Some(Do::Fields),
            (Page::Banks, '1'..='3', _) => return vector,
            (Page::Tiles, 'L', _) => return Some(Do::Plane(false)),
            (Page::Tiles, 'H', _) => return Some(Do::Plane(true)),
            (Page::Tiles, '0'..='3', _) => return digit.map(Do::Paint),
            (Page::Resources, 'L', _) => return Some(Do::Load),
            (Page::Resources, 'E', _) => return Some(Do::Edit),
            (Page::Resources, 'A', _) => return Some(Do::Attribute),
            (Page::Resources, ' ', _) => return Some(Do::Background),
            (Page::Resources, 'S', _) if self.asset(call).is_some_and(Asset::is_encoded) => {
                return Some(Do::Store);
            }
            _ => {}
        }
        Some(match (letter, key) {
            (_, Key::Enter) => Do::Follow,
            ('D', _) => Do::Decode,
            ('T', _) => Do::Tiles,
            ('R', _) => Do::Resources,
            ('P', _) => Do::SelectBank(Domain::Prg),
            ('C', _) => Do::SelectBank(Domain::Chr),
            ('G', _) => Do::Source,
            _ => return None,
        })
    }

    /// The bytes that the selection of a page stands for.
    fn source(&self, call: &Call<'_>) -> Option<Range> {
        match self.page {
            Page::Header | Page::Flags | Page::Structures => None,
            Page::Fields => Some(Range {
                offset: header::byte(self.row) as u64,
                len: 1,
            }),
            Page::Banks => call.cartridge().bank_range(self.domain(), self.bank),
            Page::Tiles => self.tile_offset(call).map(|offset| Range {
                offset,
                len: TILE_BYTES,
            }),
            Page::Resources => self.asset(call).map(|asset| asset.source),
        }
    }

    /// The byte of an open resource under the cursor.
    fn asset_index(&self, asset: &Asset, attribute: bool) -> Result<u64, String> {
        let cursor = &self.cursor;
        let cell = usize::from(cursor.y) * 32 + usize::from(cursor.x);
        let index = match (&asset.kind, attribute) {
            _ if !cursor.focused => None,
            (AssetKind::Nametable, true) => Some(attribute_index(cursor.x, cursor.y)),
            (AssetKind::Nametable, false) => Some(cell),
            (AssetKind::PointerTable { .. }, false) => Some(cursor.index * 2),
            (AssetKind::Text { .. } | AssetKind::Palette, false) => Some(cursor.index),
            _ => None,
        };
        match index {
            Some(index) => Ok(index as u64),
            None if attribute => Err(CELL_NEEDED.into()),
            None => Ok(0),
        }
    }

    /// The offset of the first selected byte.
    fn source_byte(&self, call: &Call<'_>, attribute: bool) -> Result<u64, String> {
        if self.page == Page::Resources
            && let Some(asset) = self.asset(call)
        {
            return asset.byte_offset(self.asset_index(asset, attribute)?);
        }
        if attribute {
            return Err(CELL_NEEDED.into());
        }
        self.source(call)
            .map(|range| range.offset)
            .ok_or_else(|| NO_SOURCE.into())
    }

    fn move_cursor(&mut self, call: &Call<'_>, step: Move) {
        match self.page {
            Page::Flags => {}
            Page::Header => self.note = step.advance_index(self.note, call.image.notes.len()),
            Page::Structures => {
                self.structure = step.advance_index(self.structure, call.image.structures.len());
            }
            Page::Fields => self.row = step.advance_index(self.row, header::ROWS),
            Page::Banks => {
                let selected = match step {
                    Move::Left => {
                        self.domain = Some(Domain::Prg);
                        call.banks.prg.unwrap_or(0)
                    }
                    Move::Right => {
                        self.domain = Some(Domain::Chr);
                        self.tile_bank(call).unwrap_or(0)
                    }
                    _ => self.bank,
                };
                let count = call.cartridge().bank_count(self.domain());
                self.bank = step.advance(selected, count);
            }
            Page::Tiles => match step {
                Move::Left => self.x = self.x.saturating_sub(1),
                Move::Right => self.x = (self.x + 1).min(7),
                Move::Up => self.y = self.y.saturating_sub(1),
                Move::Down => self.y = (self.y + 1).min(7),
                _ => self.tile = step.advance(self.tile, TILES),
            },
            Page::Resources if !self.cursor.focused => {
                self.asset = step.advance_index(self.asset, call.assets.len());
                self.cursor = ResourceCursor::default();
            }
            Page::Resources => {
                if let Some(asset) = self.asset(call) {
                    self.cursor = moved(&self.cursor, asset, step, Self::resource_columns(call));
                }
            }
        }
    }

    /// Select a bank that the board switches.
    fn select_bank(
        &mut self,
        call: &mut Call<'_>,
        domain: Domain,
        bank: u64,
    ) -> Result<Action, String> {
        let label = domain.label();
        if call.cartridge().switchable() != Some(domain) {
            return Err(format!(
                "{label} bank is unavailable in this mapper profile"
            ));
        }
        if bank >= call.cartridge().selectable(domain) {
            return Err(format!("{label} bank {bank} has no bytes in this file"));
        }
        (self.domain, self.bank) = (Some(domain), bank);
        self.tile_colors = None;
        // The editor selects the bank after this reply. Its windows show the
        // new one already.
        call.banks = map::banks(call.cartridge(), Some(bank));
        Ok(Action::Bank(map::SLOT, bank))
    }

    fn perform(&mut self, call: &mut Call<'_>, action: Do) -> Outcome {
        let opens = matches!(
            action,
            Do::Flags | Do::Fields | Do::Banks | Do::Tiles | Do::Resources | Do::Structures
        );
        if opens && self.page == Page::Header {
            self.select_from_cursor(call);
        }
        match action {
            Do::Flags => self.page = Page::Flags,
            Do::Fields => self.page = Page::Fields,
            Do::Structures => self.page = Page::Structures,
            Do::Resources => self.page = Page::Resources,
            Do::Banks => self.page = Page::Banks,
            Do::Header => self.page = Page::Header,
            Do::Tiles => self.open_tiles(call)?,
            Do::GoHeader => return Ok(Action::Offset(0, Mode::Keep).into()),
            Do::Entry => return Self::follow_vector(call, 1, Mode::Keep),
            Do::Decode => return Self::follow_vector(call, 1, Mode::Code),
            Do::Vector(index) => return Self::follow_vector(call, index, Mode::Keep),
            Do::Field(row) => self.row = row,
            Do::EnterValue => return self.enter_value(call),
            Do::Edit if self.page == Page::Fields => self.choose_value(call)?,
            Do::Edit => return self.edit_asset(call),
            Do::Load => {
                return Ok(Prompt {
                    id: PROMPT_PROFILE,
                    kind: PromptKind::File,
                    columns: 72,
                    title: " Asset profile ".into(),
                    label: "JSON file name".into(),
                    value: String::new(),
                }
                .into());
            }
            Do::Store => return self.store(call),
            Do::Mark => {
                let range = self.source(call).ok_or("No physical bytes to mark")?;
                return Ok(Action::Mark(range.offset, range.len).into());
            }
            Do::Source | Do::Attribute => {
                let offset = self.source_byte(call, action == Do::Attribute)?;
                return Ok(Action::Offset(offset, Mode::Hex).into());
            }
            Do::RecordSource => {
                if let Some(row) = call.image.structures.get(self.structure) {
                    return Ok(Action::Offset(row.record.offset, Mode::Hex).into());
                }
            }
            Do::SelectBank(domain) => {
                let current = match domain {
                    Domain::Prg => call.banks.prg,
                    Domain::Chr => call.banks.chr,
                };
                let count = call.cartridge().selectable(domain).max(1);
                let next = current.map_or(0, |bank| (bank + 1) % count);
                return Ok(self.select_bank(call, domain, next)?.into());
            }
            Do::Move(step) => self.move_cursor(call, step),
            Do::Paint(color) => return self.paint(call, color),
            Do::Plane(high) => {
                let tile = self.tile_offset(call).ok_or("No CHR tile selected")?;
                let pixel =
                    Tile::pixel_source(tile, self.x, self.y).ok_or("No physical pixel backing")?;
                let offset = if high { pixel.high } else { pixel.low };
                return Ok(Action::Offset(offset, Mode::Hex).into());
            }
            Do::Background => {
                if !self.has_background(call) {
                    return Err(
                        "No background palette and pattern table declared for this map".into(),
                    );
                }
                self.cursor.focused = true;
                self.cursor.graphic = !self.cursor.graphic;
            }
            Do::Follow => return self.follow(call),
        }
        Ok(Effects::default())
    }

    fn has_background(&self, call: &Call<'_>) -> bool {
        let backgrounds = self.profile.iter().flat_map(|profile| &profile.backgrounds);
        self.asset(call).is_some_and(|asset| {
            backgrounds
                .into_iter()
                .any(|background| background.nametable == asset.name)
        })
    }

    /// Open the tile page, from a cell of a background with its colors.
    fn open_tiles(&mut self, call: &mut Call<'_>) -> Result<(), String> {
        if self.page == Page::Resources && self.cursor.focused && self.has_background(call) {
            return self.open_cell(call);
        }
        if self.page == Page::Banks
            && self.domain() == Domain::Chr
            && call.cartridge().profile != MapperProfile::Cnrom
        {
            self.chr_bank = self.bank;
        }
        self.tile_parent = (self.page == Page::Banks).then_some(Page::Banks);
        self.tile_colors = None;
        self.page = Page::Tiles;
        Ok(())
    }

    fn open_cell(&mut self, call: &mut Call<'_>) -> Result<(), String> {
        let profile = self.profile.as_ref().ok_or("No background selected")?;
        let asset = call
            .assets
            .get(self.asset)
            .ok_or("No background selected")?;
        let background = profile
            .background(
                &mut *call.source,
                &call.image.cartridge,
                &call.assets,
                &asset.name,
            )?
            .ok_or("No background selected")?;
        let cells = asset.read(&mut *call.source)?;
        let cell = NametableCell::read(&cells, self.cursor.x, self.cursor.y).ok_or(CELL_NEEDED)?;
        let bank = background.spec.chr_bank;
        if call.cartridge().switchable() == Some(Domain::Chr) && call.banks.chr != Some(bank) {
            return Err("Select the declared CNROM bank before following this tile".into());
        }
        self.tile = u64::from(background.spec.pattern_table) * 256 + u64::from(cell.tile);
        self.chr_bank = bank;
        self.tile_colors = Some(TileColors {
            colors: background.swatches(cell),
            source: background.palette_source,
            palette: background.spec.palette,
        });
        self.tile_parent = Some(Page::Resources);
        self.page = Page::Tiles;
        Ok(())
    }

    fn follow_vector(call: &Call<'_>, index: usize, mode: Mode) -> Outcome {
        let vector = call
            .cartridge()
            .vectors(call.banks)
            .get(index)
            .copied()
            .flatten()
            .ok_or("Vector bytes are unavailable")?;
        if vector.target.file.is_none() {
            return Err("Vector target is unresolved for this bank context".into());
        }
        Ok(Action::Address(vector.address, mode).into())
    }

    fn selected_field(&self, call: &Call<'_>) -> Result<Field, String> {
        header::field(self.row, call.cartridge())
            .ok_or_else(|| "This header byte is for inspection only".into())
    }

    fn choose_value(&mut self, call: &Call<'_>) -> Result<(), String> {
        let field = self.selected_field(call)?;
        self.choice = Some((field, usize::from(field.value(call.cartridge()))));
        Ok(())
    }

    fn enter_value(&self, call: &Call<'_>) -> Outcome {
        let field = self.selected_field(call)?;
        Ok(Prompt {
            id: PROMPT_HEADER,
            kind: PromptKind::Text,
            columns: 76,
            title: format!(" {} ", field.name()),
            label: "Value".into(),
            value: field.value(call.cartridge()).to_string(),
        }
        .into())
    }

    fn review_field(call: &Call<'_>, field: Field, value: u8) -> Outcome {
        let edit = HeaderEdit::new(call.cartridge(), field, value)?;
        Ok(Proposal {
            changes: vec![(edit.offset, edit.after)],
            review: [
                format!(
                    " Review {} FO {:X}: {:02X} -> {:02X}",
                    edit.field.name(),
                    edit.offset,
                    edit.before,
                    edit.after
                ),
                " One header byte. Section sizes stay unchanged".into(),
            ],
            first_change: edit.offset,
        }
        .into())
    }

    fn paint(&self, call: &mut Call<'_>, color: u8) -> Outcome {
        let bank = self
            .tile_bank(call)
            .ok_or("Select a CNROM CHR bank first")?;
        let (offset, before) =
            Tile::read(&mut *call.source, &call.image.cartridge, bank, self.tile)?;
        let edit = TileEdit::new(offset, before, self.x, self.y, color)?;
        let [low, high] = [edit.row(false), edit.row(true)];
        let row =
            |(at, before, after): (u64, u8, u8)| format!("{at:08X}  {before:02X} -> {after:02X}");
        let color = |tile: Tile| tile.pixel(self.x, self.y).unwrap_or_default();
        Ok(Effects {
            tile: Some(edit.after),
            ..Proposal {
                changes: vec![(low.0, low.2), (high.0, high.2)],
                review: [
                    format!(
                        " Review pixel ({},{}): {} -> {}",
                        self.x,
                        self.y,
                        color(edit.before),
                        color(edit.after)
                    ),
                    format!(" L {}    H {}", row(low), row(high)),
                ],
                first_change: edit.first_change(),
            }
            .into()
        })
    }

    fn edit_asset(&self, call: &mut Call<'_>) -> Outcome {
        let asset = call.assets.get(self.asset).ok_or("Load a profile first")?;
        if asset.is_encoded() {
            return Err("RLE edit unavailable without a qualified inverse".into());
        }
        let offset = asset.byte_offset(self.asset_index(asset, false)?)?;
        let mut byte = [0];
        call.source.read(offset, &mut byte)?;
        Ok(Prompt {
            id: PROMPT_ASSET_BYTE,
            kind: PromptKind::Text,
            columns: 36,
            title: " Resource byte ".into(),
            label: format!("{offset:08X}"),
            value: format!("{:02X}", byte[0]),
        }
        .into())
    }

    /// `value` for the selected byte, or `index=value`.
    fn review_asset_byte(&self, call: &mut Call<'_>, text: &str) -> Outcome {
        let asset = call.assets.get(self.asset).ok_or("Select an asset first")?;
        if asset.is_encoded() {
            return Err("RLE edit unavailable without a qualified inverse".into());
        }
        let (index, value) = match text.split_once('=') {
            Some((index, value)) => {
                let index = index.trim().parse().map_err(|_| "Invalid byte index")?;
                (index, value)
            }
            None => (self.asset_index(asset, false)?, text),
        };
        let value = value.trim();
        let digits = value.strip_prefix("0x").unwrap_or(value);
        let after = u8::from_str_radix(digits, 16).map_err(|_| "Invalid hexadecimal byte")?;
        let offset = asset.byte_offset(index)?;
        let mut before = [0];
        call.source.read(offset, &mut before)?;
        Ok(Proposal {
            changes: vec![(offset, after)],
            review: [
                format!(
                    " Review asset FO {offset:08X}: {:02X} -> {after:02X}",
                    before[0]
                ),
                format!(" {}", asset.name),
            ],
            first_change: offset,
        }
        .into())
    }

    fn store(&self, call: &mut Call<'_>) -> Outcome {
        let asset = call.assets.get(self.asset).ok_or("No resource to export")?;
        let title = if asset.is_encoded() {
            " Store decoded bytes "
        } else {
            " Store resource "
        };
        Ok(Effects {
            derived: asset.shown(&mut *call.source)?,
            ..Prompt {
                id: PROMPT_STORE,
                kind: PromptKind::Store,
                columns: 70,
                title: title.into(),
                label: String::new(),
                // The name comes from the offset: the profile is not trusted
                // with the place of a file.
                value: format!("NES_{:08X}.bin", asset.source.offset),
            }
            .into()
        })
    }

    fn stored(&self, call: &Call<'_>) -> Outcome {
        let message = self.asset(call).map(|asset| {
            let kind = if asset.is_encoded() { "decoded" } else { "raw" };
            format!("Exported {} {kind} bytes", shown_len(&asset.kind))
        });
        Ok(Effects {
            message,
            ..Effects::default()
        })
    }

    fn answer(&mut self, call: &mut Call<'_>, id: u16, answer: &[u8]) -> Outcome {
        if id == PROMPT_PROFILE {
            let profile = Profile::from_json(answer)?;
            call.assets = profile.resolve(&mut *call.source, &call.image.cartridge)?;
            self.profile = Some(profile);
            self.accepted = Some(answer.to_vec());
            self.asset = 0;
            self.cursor = ResourceCursor::default();
            self.tile_colors = None;
            return Ok(Effects::default());
        }
        let text = std::str::from_utf8(answer).map_err(|_| "The value is not text")?;
        match id {
            PROMPT_ASSET_BYTE => self.review_asset_byte(call, text),
            PROMPT_HEADER => {
                let field = self.selected_field(call)?;
                let value = text.trim().parse().map_err(|_| "Invalid header value")?;
                Self::review_field(call, field, value)
            }
            _ => Ok(Effects::default()),
        }
    }

    /// Enter: where the selection leads.
    fn follow(&mut self, call: &mut Call<'_>) -> Outcome {
        match self.page {
            Page::Fields if header::field(self.row, call.cartridge()).is_some() => {
                self.choose_value(call)?;
                Ok(Effects::default())
            }
            Page::Structures => {
                let row = call.image.structures.get(self.structure);
                let target = row.and_then(|row| row.target(call.cartridge(), call.banks));
                Ok(match target {
                    Some(range) => Action::Offset(range.offset, Mode::Hex).into(),
                    None => Effects {
                        message: Some("No mapped destination. R opens the source bytes".into()),
                        ..Effects::default()
                    },
                })
            }
            Page::Banks if self.domain() == Domain::Chr => {
                let selected = if call.cartridge().switchable() == Some(Domain::Chr) {
                    Some(self.select_bank(call, Domain::Chr, self.bank)?)
                } else {
                    None
                };
                self.chr_bank = self.bank;
                self.tile = 0;
                self.tile_colors = None;
                self.tile_parent = Some(Page::Banks);
                self.page = Page::Tiles;
                Ok(selected.map_or_else(Effects::default, Effects::from))
            }
            Page::Banks if call.cartridge().switchable() == Some(Domain::Prg) => {
                Ok(self.select_bank(call, Domain::Prg, self.bank)?.into())
            }
            Page::Resources if !self.cursor.focused && self.asset(call).is_some() => {
                self.cursor.focused = true;
                Ok(Effects::default())
            }
            Page::Resources
                if self
                    .asset(call)
                    .is_some_and(|asset| matches!(asset.kind, AssetKind::PointerTable { .. })) =>
            {
                self.follow_pointer(call)
            }
            _ => Ok(Action::Offset(self.source_byte(call, false)?, Mode::Hex).into()),
        }
    }

    fn follow_pointer(&self, call: &mut Call<'_>) -> Outcome {
        let asset = call.assets.get(self.asset).ok_or(NO_SOURCE)?;
        let pointers = asset.pointers(&mut *call.source, &call.image.cartridge, call.banks)?;
        let target = pointers
            .get(self.cursor.index)
            .filter(|target| target.file.is_some())
            .ok_or("CPU target has no qualified PRG backing")?;
        Ok(Action::Address(target.address, Mode::Hex).into())
    }
}

/// The cursor of an open resource after a step.
fn moved(cursor: &ResourceCursor, asset: &Asset, step: Move, columns: usize) -> ResourceCursor {
    let mut cursor = *cursor;
    match &asset.kind {
        AssetKind::Nametable => match step {
            Move::Left => cursor.x = cursor.x.saturating_sub(1),
            Move::Right => cursor.x = (cursor.x + 1).min(31),
            _ => cursor.y = step.advance(u64::from(cursor.y), 30) as u8,
        },
        AssetKind::PointerTable { entries } => {
            cursor.index = step.advance_index(cursor.index, usize::from(*entries));
        }
        kind => {
            let row = stride(kind, columns);
            // Decoded bytes have no byte of their own in the file, so the
            // cursor of an encoded resource is a row.
            let byte = usize::from(!asset.is_encoded());
            let bracket = if asset.is_encoded() { row } else { 0 };
            let at = cursor.index;
            let last = shown_len(kind).saturating_sub(1);
            cursor.index = match step {
                Move::Left => at.saturating_sub(byte),
                Move::Right => at.saturating_add(byte),
                Move::Up => at.saturating_sub(row),
                Move::Down => at.saturating_add(row),
                Move::PageUp => at.saturating_sub(row * 8),
                Move::PageDown => at.saturating_add(row * 8),
                Move::Back => at.saturating_sub(bracket),
                Move::Forward => at.saturating_add(bracket),
                Move::Home => 0,
                Move::End => last,
            }
            .min(last);
        }
    }
    cursor
}

#[cfg(test)]
mod tests;
