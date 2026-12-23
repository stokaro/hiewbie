//! Asset profiles: opt-in, bounded descriptions of the resources of one
//! cartridge. No resource is inferred from arbitrary PRG bytes. The author of
//! the profile declares every source, palette and background.

use crate::Source;
use crate::cartridge::{Banks, Cartridge, Domain, Mapping, Range};
use crate::chr::Tile;
use crate::json::{self, Fields, Value};
use crate::text::is_display_control;

const MAX_PROFILE_BYTES: usize = 64 * 1024;
const MAX_RESOURCES: usize = 128;
const MAX_NAME_BYTES: usize = 80;
/// The most source or decoded bytes of a resource.
const MAX_RESOURCE_BYTES: u64 = 1024;
const MAX_MARKER_BYTES: usize = 32;
/// Colors of the six-bit NES palette.
const PALETTE_CODES: usize = 64;

pub type Rgb = [u8; 3];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Profile {
    pub version: u16,
    pub name: String,
    pub identity: Identity,
    /// Swatches for the indices 0 to 3 of a tile. They are preview colors
    /// only; no NES palette or file bytes are inferred.
    pub preview_palette: Option<[Rgb; 4]>,
    pub resources: Vec<Resource>,
    /// Display colors by NES palette code; 64 or none.
    pub preview_rgb: Vec<Rgb>,
    pub backgrounds: Vec<BackgroundSpec>,
}

/// A profile applies only to one cartridge layout with an exact marker in a
/// physical PRG bank.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub mapper: u16,
    pub prg_rom_bytes: u64,
    pub chr_rom_bytes: u64,
    pub marker_bank: u64,
    pub marker_offset: u16,
    pub marker_bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resource {
    pub name: String,
    pub prg_bank: u64,
    pub bank_offset: u16,
    pub kind: AssetKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetKind {
    Nametable,
    Palette,
    PointerTable {
        entries: u16,
    },
    Text {
        length: u16,
    },
    /// Explicit pairs of a nonzero count and a value.
    RlePairs {
        encoded_length: u16,
        decoded_length: u16,
    },
}

impl AssetKind {
    pub fn byte_len(&self) -> u64 {
        match self {
            Self::Nametable => 1024,
            Self::Palette => 32,
            Self::PointerTable { entries } => u64::from(*entries) * 2,
            Self::Text { length } => u64::from(*length),
            Self::RlePairs { encoded_length, .. } => u64::from(*encoded_length),
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Nametable => "nametable and attributes",
            Self::Palette => "palette indices",
            Self::PointerTable { .. } => "16-bit CPU pointer table",
            Self::Text { .. } => "raw text bytes",
            Self::RlePairs { .. } => "RLE count/value pairs (view only)",
        }
    }

    /// The label of the resource list.
    pub const fn short_label(&self) -> &'static str {
        match self {
            Self::Nametable => "Nametable + attrs",
            Self::Palette => "Palette indices",
            Self::Text { .. } => "Text bytes",
            Self::PointerTable { .. } => "16-bit CPU pointers",
            Self::RlePairs { .. } => "RLE pairs",
        }
    }

    fn read(value: Value) -> Result<Self, String> {
        let mut fields = Fields::new(value, "the kind of a resource")?;
        let kind = match fields.text("type")?.as_str() {
            "nametable" => Self::Nametable,
            "palette" => Self::Palette,
            "pointer_table" => Self::PointerTable {
                entries: fields.number("entries")?,
            },
            "text" => Self::Text {
                length: fields.number("length")?,
            },
            "rle_pairs" => Self::RlePairs {
                encoded_length: fields.number("encoded_length")?,
                decoded_length: fields.number("decoded_length")?,
            },
            _ => return Err("a resource has an unknown type".into()),
        };
        fields.finish()?;
        Ok(kind)
    }

    fn json(&self) -> String {
        let text = |name: &str| ("type", json::quoted(name));
        match self {
            Self::Nametable => json::object([text("nametable")]),
            Self::Palette => json::object([text("palette")]),
            Self::PointerTable { entries } => {
                json::object([text("pointer_table"), ("entries", entries.to_string())])
            }
            Self::Text { length } => json::object([text("text"), ("length", length.to_string())]),
            Self::RlePairs {
                encoded_length,
                decoded_length,
            } => json::object([
                text("rle_pairs"),
                ("encoded_length", encoded_length.to_string()),
                ("decoded_length", decoded_length.to_string()),
            ]),
        }
    }
}

/// The palette and the pattern table of one nametable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackgroundSpec {
    pub nametable: String,
    pub palette: String,
    pub chr_bank: u64,
    pub pattern_table: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NametableCell {
    pub tile: u8,
    pub palette: u8,
}

impl NametableCell {
    pub fn read(bytes: &[u8], x: u8, y: u8) -> Option<Self> {
        if x >= 32 || y >= 30 {
            return None;
        }
        let tile = *bytes.get(usize::from(y) * 32 + usize::from(x))?;
        let attribute = *bytes.get(attribute_index(x, y))?;
        let shift = ((y % 4) / 2) * 4 + ((x % 4) / 2) * 2;
        Some(Self {
            tile,
            palette: (attribute >> shift) & 3,
        })
    }
}

/// The attribute byte of a cell, as an index into the nametable.
pub fn attribute_index(x: u8, y: u8) -> usize {
    960 + usize::from(y / 4) * 8 + usize::from(x / 4)
}

/// A resource in the bytes of the cartridge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Asset {
    pub name: String,
    pub kind: AssetKind,
    pub bank: u64,
    pub source: Range,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME_BYTES && !name.chars().any(is_display_control)
}

impl Identity {
    fn read(value: Value) -> Result<Self, String> {
        let mut fields = Fields::new(value, "identity")?;
        let identity = Self {
            mapper: fields.number("mapper")?,
            prg_rom_bytes: fields.number("prg_rom_bytes")?,
            chr_rom_bytes: fields.number("chr_rom_bytes")?,
            marker_bank: fields.number("marker_bank")?,
            marker_offset: fields.number("marker_offset")?,
            marker_bytes: fields
                .list("marker_bytes")?
                .iter()
                .map(json::number)
                .collect::<Option<_>>()
                .ok_or("marker_bytes of identity takes numbers from 0 to 255")?,
        };
        fields.finish()?;
        Ok(identity)
    }
}

impl Resource {
    fn read(value: Value) -> Result<Self, String> {
        let mut fields = Fields::new(value, "a resource")?;
        let resource = Self {
            name: fields.text("name")?,
            prg_bank: fields.number("prg_bank")?,
            bank_offset: fields.number("bank_offset")?,
            kind: AssetKind::read(fields.take("kind")?)?,
        };
        fields.finish()?;
        Ok(resource)
    }

    pub fn json(&self) -> String {
        json::object([
            ("name", json::quoted(&self.name)),
            ("prg_bank", self.prg_bank.to_string()),
            ("bank_offset", self.bank_offset.to_string()),
            ("kind", self.kind.json()),
        ])
    }
}

impl BackgroundSpec {
    fn read(value: Value) -> Result<Self, String> {
        let mut fields = Fields::new(value, "a background")?;
        let spec = Self {
            nametable: fields.text("nametable")?,
            palette: fields.text("palette")?,
            chr_bank: fields.number("chr_bank")?,
            pattern_table: fields.number("pattern_table")?,
        };
        fields.finish()?;
        Ok(spec)
    }

    fn json(&self) -> String {
        json::object([
            ("nametable", json::quoted(&self.nametable)),
            ("palette", json::quoted(&self.palette)),
            ("chr_bank", self.chr_bank.to_string()),
            ("pattern_table", self.pattern_table.to_string()),
        ])
    }
}

fn colors(value: &Value) -> Option<Vec<Rgb>> {
    match value {
        Value::List(items) => items.iter().map(json::numbers).collect(),
        _ => None,
    }
}

impl Profile {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_PROFILE_BYTES {
            return Err("NES asset profile exceeds 64 KiB".into());
        }
        let profile = json::parse(bytes)
            .and_then(Self::read)
            .map_err(|error| format!("Invalid NES asset profile: {error}"))?;
        profile.validate()?;
        Ok(profile)
    }

    fn read(value: Value) -> Result<Self, String> {
        let mut fields = Fields::new(value, "the profile")?;
        let profile = Self {
            version: fields.number("version")?,
            name: fields.text("name")?,
            identity: Identity::read(fields.take("identity")?)?,
            preview_palette: fields
                .optional("preview_palette")
                .map(|value| {
                    colors(&value)
                        .and_then(|colors| colors.try_into().ok())
                        .ok_or("preview_palette takes four colors of three bytes")
                })
                .transpose()?,
            resources: fields
                .list("resources")?
                .into_iter()
                .map(Resource::read)
                .collect::<Result<_, _>>()?,
            preview_rgb: fields
                .optional("preview_rgb")
                .map(|value| colors(&value).ok_or("preview_rgb takes colors of three bytes"))
                .transpose()?
                .unwrap_or_default(),
            backgrounds: match fields.optional("backgrounds") {
                None => Vec::new(),
                Some(Value::List(items)) => items
                    .into_iter()
                    .map(BackgroundSpec::read)
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err("backgrounds is not a list".into()),
            },
        };
        fields.finish()?;
        Ok(profile)
    }

    /// The rules that need no cartridge.
    fn validate(&self) -> Result<(), String> {
        let marker = self.identity.marker_bytes.len();
        if self.version != 1
            || !(1..=MAX_MARKER_BYTES).contains(&marker)
            || !valid_name(&self.name)
            || self.resources.len() > MAX_RESOURCES
        {
            return Err(
                "NES asset profile version, identity, name or resource count is invalid".into(),
            );
        }
        for (index, resource) in self.resources.iter().enumerate() {
            if !valid_name(&resource.name)
                || !(1..=MAX_RESOURCE_BYTES).contains(&resource.kind.byte_len())
            {
                return Err("NES asset resource name or size is invalid".into());
            }
            if self.resources[..index]
                .iter()
                .any(|other| other.name == resource.name)
            {
                return Err("NES asset resource names must be unique".into());
            }
        }
        if self.backgrounds.len() > MAX_RESOURCES
            || (!self.backgrounds.is_empty() || !self.preview_rgb.is_empty())
                && self.preview_rgb.len() != PALETTE_CODES
        {
            return Err(
                "NES backgrounds need 64 explicit preview RGB values and at most 128 maps".into(),
            );
        }
        for (index, spec) in self.backgrounds.iter().enumerate() {
            let declared = |name: &str, kind: &AssetKind| {
                self.resources
                    .iter()
                    .any(|resource| resource.name == name && resource.kind == *kind)
            };
            if spec.pattern_table > 1
                || self.backgrounds[..index]
                    .iter()
                    .any(|other| other.nametable == spec.nametable)
                || !declared(&spec.nametable, &AssetKind::Nametable)
                || !declared(&spec.palette, &AssetKind::Palette)
            {
                return Err("Invalid NES nametable, palette or pattern table association".into());
            }
        }
        Ok(())
    }

    /// Check the profile against a cartridge and find every resource, or
    /// refuse them all. The sources name physical banks, so the selected
    /// banks do not matter.
    pub fn resolve(
        &self,
        source: &mut dyn Source,
        cartridge: &Cartridge,
    ) -> Result<Vec<Asset>, String> {
        self.validate()?;
        let identity = &self.identity;
        if cartridge.mapper != Some(identity.mapper)
            || cartridge.prg.declared != identity.prg_rom_bytes
            || cartridge.chr.declared != identity.chr_rom_bytes
        {
            return Err("NES asset profile identity does not match".into());
        }
        let bank = cartridge
            .bank_range(Domain::Prg, identity.marker_bank)
            .ok_or("NES asset profile marker bank is unavailable")?;
        let at = u64::from(identity.marker_offset);
        if at + identity.marker_bytes.len() as u64 > bank.len {
            return Err("NES asset profile marker is outside its bank".into());
        }
        let mut marker = vec![0; identity.marker_bytes.len()];
        source.read(bank.offset + at, &mut marker)?;
        if marker != identity.marker_bytes {
            return Err("NES asset profile marker does not match".into());
        }
        if self.backgrounds.iter().any(|background| {
            cartridge
                .bank_range(Domain::Chr, background.chr_bank)
                .is_none()
        }) {
            return Err("Profile background needs a complete physical CHR bank".into());
        }
        let mut assets = Vec::with_capacity(self.resources.len());
        for resource in &self.resources {
            let bank = cartridge
                .bank_range(Domain::Prg, resource.prg_bank)
                .ok_or("NES asset source bank is incomplete or unavailable")?;
            let at = u64::from(resource.bank_offset);
            let len = resource.kind.byte_len();
            if at + len > bank.len {
                return Err("NES asset extends outside its PRG bank".into());
            }
            let asset = Asset {
                name: resource.name.clone(),
                kind: resource.kind.clone(),
                bank: resource.prg_bank,
                source: Range {
                    offset: bank.offset + at,
                    len,
                },
            };
            if asset.is_encoded() {
                asset.decoded(source)?;
            }
            assets.push(asset);
        }
        Ok(assets)
    }

    /// The background declared for the nametable `name`, with its colors and
    /// patterns.
    pub fn background(
        &self,
        source: &mut dyn Source,
        cartridge: &Cartridge,
        assets: &[Asset],
        name: &str,
    ) -> Result<Option<Background>, String> {
        let Some(spec) = self.backgrounds.iter().find(|spec| spec.nametable == name) else {
            return Ok(None);
        };
        let palette = assets
            .iter()
            .find(|asset| asset.name == spec.palette)
            .ok_or("Missing background palette")?;
        let indices = palette.read(source)?;
        let colors = std::array::from_fn(|index| {
            let code = indices.get(index).copied().unwrap_or_default();
            self.color(code)
        });
        let bank = cartridge
            .bank_range(Domain::Chr, spec.chr_bank)
            .ok_or("Missing pattern table bank")?;
        let pattern_source = bank.offset + u64::from(spec.pattern_table) * 4096;
        let mut patterns = vec![0; 4096];
        source.read(pattern_source, &mut patterns)?;
        Ok(Some(Background {
            spec: spec.clone(),
            pattern_source,
            palette_source: palette.source.offset,
            patterns,
            colors,
        }))
    }

    /// The preview color of a NES palette code. Only its low six bits count.
    pub fn color(&self, code: u8) -> Rgb {
        self.preview_rgb
            .get(usize::from(code & 0x3f))
            .copied()
            .unwrap_or_default()
    }

    pub fn json(&self) -> String {
        let rgb = |colors: &[Rgb]| {
            json::list(
                colors
                    .iter()
                    .map(|color| json::list(color.iter().map(ToString::to_string))),
            )
        };
        let identity = &self.identity;
        let mut fields = vec![
            ("version", self.version.to_string()),
            ("name", json::quoted(&self.name)),
            (
                "identity",
                json::object([
                    ("mapper", identity.mapper.to_string()),
                    ("prg_rom_bytes", identity.prg_rom_bytes.to_string()),
                    ("chr_rom_bytes", identity.chr_rom_bytes.to_string()),
                    ("marker_bank", identity.marker_bank.to_string()),
                    ("marker_offset", identity.marker_offset.to_string()),
                    (
                        "marker_bytes",
                        json::list(identity.marker_bytes.iter().map(ToString::to_string)),
                    ),
                ]),
            ),
            (
                "preview_palette",
                json::optional(self.preview_palette.map(|colors| rgb(&colors))),
            ),
            (
                "resources",
                json::list(self.resources.iter().map(Resource::json)),
            ),
        ];
        if !self.preview_rgb.is_empty() {
            fields.push(("preview_rgb", rgb(&self.preview_rgb)));
        }
        if !self.backgrounds.is_empty() {
            let backgrounds = self.backgrounds.iter().map(BackgroundSpec::json);
            fields.push(("backgrounds", json::list(backgrounds)));
        }
        json::object(fields)
    }
}

impl Asset {
    /// The bytes of the resource need decoding before anyone looks at them.
    pub const fn is_encoded(&self) -> bool {
        matches!(self.kind, AssetKind::RlePairs { .. })
    }

    pub fn read(&self, source: &mut dyn Source) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0; self.source.len.min(MAX_RESOURCE_BYTES) as usize];
        source.read(self.source.offset, &mut bytes)?;
        Ok(bytes)
    }

    /// The output of the transformation that the profile declares.
    pub fn decoded(&self, source: &mut dyn Source) -> Result<Vec<u8>, String> {
        let AssetKind::RlePairs { decoded_length, .. } = self.kind else {
            return Err("This asset has no declared decoding transformation".into());
        };
        let limit = usize::from(decoded_length);
        if !(1..=MAX_RESOURCE_BYTES as usize).contains(&limit) || !self.source.len.is_multiple_of(2)
        {
            return Err("Invalid NES RLE encoded or decoded length".into());
        }
        let mut decoded = Vec::with_capacity(limit);
        for &[count, value] in self.read(source)?.as_chunks().0 {
            let count = usize::from(count);
            if count == 0 || count > limit - decoded.len() {
                return Err("Invalid NES RLE run length".into());
            }
            decoded.resize(decoded.len() + count, value);
        }
        if decoded.len() != limit {
            return Err("NES RLE output does not match the declared length".into());
        }
        Ok(decoded)
    }

    /// What the user sees: the decoded bytes, or the bytes as stored.
    pub fn shown(&self, source: &mut dyn Source) -> Result<Vec<u8>, String> {
        if self.is_encoded() {
            self.decoded(source)
        } else {
            self.read(source)
        }
    }

    /// The CPU targets of a pointer table; empty for other resources.
    pub fn pointers(
        &self,
        source: &mut dyn Source,
        cartridge: &Cartridge,
        banks: Banks,
    ) -> Result<Vec<Mapping>, String> {
        if !matches!(self.kind, AssetKind::PointerTable { .. }) {
            return Ok(Vec::new());
        }
        Ok(self
            .read(source)?
            .as_chunks()
            .0
            .iter()
            .map(|word| cartridge.cpu(banks, u16::from_le_bytes(*word)))
            .collect())
    }

    /// The file offset of byte `index` of the source.
    pub fn byte_offset(&self, index: u64) -> Result<u64, String> {
        if index >= self.source.len {
            return Err("NES asset byte is outside the declared resource".into());
        }
        Ok(self.source.offset + index)
    }
}

/// One nametable's patterns and colors, ready to draw.
#[derive(Clone, Debug)]
pub struct Background {
    pub spec: BackgroundSpec,
    pub pattern_source: u64,
    pub palette_source: u64,
    patterns: Vec<u8>,
    colors: [Rgb; 16],
}

impl Background {
    /// The colors of a cell. Index 0 always has the shared background color.
    pub fn swatches(&self, cell: NametableCell) -> [Rgb; 4] {
        let start = usize::from(cell.palette & 3) * 4;
        [
            self.colors[0],
            self.colors[start + 1],
            self.colors[start + 2],
            self.colors[start + 3],
        ]
    }

    pub fn tile(&self, id: u8) -> Tile {
        let start = usize::from(id) * 16;
        let mut planes = [0; 16];
        planes.copy_from_slice(&self.patterns[start..start + 16]);
        Tile { planes }
    }
}
