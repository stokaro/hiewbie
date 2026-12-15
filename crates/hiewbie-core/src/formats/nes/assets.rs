//! Opt-in, bounded cartridge resource profiles. No resource is inferred from
//! arbitrary PRG bytes; every source is declared by the analyst's profile.

use super::{AddressDomain, BankContext, Cartridge, Mapping};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset, LiteralReplacement};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MAX_PROFILE_BYTES: usize = 64 * 1024;
const MAX_RESOURCES: usize = 128;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetProfile {
    pub version: u16,
    pub name: String,
    pub identity: ProfileIdentity,
    /// Optional analyst-selected RGB swatches for indices 0..3. These are
    /// preview colors only; no NES palette or file bytes are inferred.
    #[serde(default)]
    pub preview_palette: Option<[[u8; 3]; 4]>,
    pub resources: Vec<ResourceSpec>,
    /// Optional RGB display values indexed by the six-bit NES palette code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preview_rgb: Vec<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backgrounds: Vec<super::BackgroundSpec>,
}

/// A profile applies only to a declared cartridge layout and an exact marker
/// in a physical PRG bank. The marker is authored by the profile, not inferred.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileIdentity {
    pub mapper: u16,
    pub prg_rom_bytes: u64,
    pub chr_rom_bytes: u64,
    pub marker_bank: u64,
    pub marker_offset: u16,
    pub marker_bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceSpec {
    pub name: String,
    pub prg_bank: u64,
    pub bank_offset: u16,
    pub kind: AssetKind,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssetKind {
    Nametable,
    Palette,
    PointerTable {
        entries: u16,
    },
    Text {
        length: u16,
    },
    /// Explicit (nonzero count, value) byte pairs. No implicit RLE detection.
    RlePairs {
        encoded_length: u16,
        decoded_length: u16,
    },
}

impl AssetKind {
    #[must_use]
    pub fn byte_len(&self) -> u64 {
        match self {
            Self::Nametable => 1024,
            Self::Palette => 32,
            Self::PointerTable { entries } => u64::from(*entries) * 2,
            Self::Text { length } => u64::from(*length),
            Self::RlePairs { encoded_length, .. } => u64::from(*encoded_length),
        }
    }

    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Nametable => "nametable and attributes",
            Self::Palette => "palette indices",
            Self::PointerTable { .. } => "16-bit CPU pointer table",
            Self::Text { .. } => "raw text bytes",
            Self::RlePairs { .. } => "RLE count/value pairs (view only)",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NametableCell {
    pub tile: u8,
    pub palette: u8,
}

impl NametableCell {
    #[must_use]
    pub fn read(bytes: &[u8], x: u8, y: u8) -> Option<Self> {
        if x >= 32 || y >= 30 {
            return None;
        }
        let tile = *bytes.get(usize::from(y) * 32 + usize::from(x))?;
        let attribute = *bytes.get(960 + usize::from(y / 4) * 8 + usize::from(x / 4))?;
        let shift = ((y % 4) / 2) * 4 + ((x % 4) / 2) * 2;
        Some(Self {
            tile,
            palette: (attribute >> shift) & 3,
        })
    }
}

#[derive(Clone, Debug)]
pub struct AssetView {
    revision: DocumentRevision,
    pub(crate) context: super::BankContext,
    pub(super) name: String,
    pub(super) kind: AssetKind,
    pub(super) bank: u64,
    pub(super) offset: FileOffset,
    pub(super) len: u64,
}

impl AssetProfile {
    pub fn from_json(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_PROFILE_BYTES {
            return Err(Error::Unavailable("NES asset profile exceeds 64 KiB"));
        }
        let profile: Self = serde_json::from_slice(bytes)
            .map_err(|error| Error::Analysis(format!("Invalid NES asset profile: {error}")))?;
        if profile.version != 1
            || profile.identity.marker_bytes.is_empty()
            || profile.identity.marker_bytes.len() > 32
            || profile
                .name
                .chars()
                .any(crate::encoding::is_display_control)
            || profile.name.is_empty()
            || profile.name.len() > 80
            || profile.resources.len() > MAX_RESOURCES
        {
            return Err(Error::Unavailable(
                "NES asset profile version, identity, name or resource count is invalid",
            ));
        }
        if profile.resources.iter().any(|resource| {
            resource
                .name
                .chars()
                .any(crate::encoding::is_display_control)
                || resource.name.is_empty()
                || resource.name.len() > 80
                || resource.kind.byte_len() == 0
                || resource.kind.byte_len() > 1024
        }) {
            return Err(Error::Unavailable(
                "NES asset resource name or size is invalid",
            ));
        }
        let mut names = HashSet::new();
        if profile
            .resources
            .iter()
            .any(|resource| !names.insert(&resource.name))
        {
            return Err(Error::Unavailable(
                "NES asset resource names must be unique",
            ));
        }
        profile.validate_backgrounds()?;
        Ok(profile)
    }

    /// Validate every declared resource before exposing any. The profile does
    /// not require the selected CPU bank because sources name physical banks.
    pub fn resolve<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        cartridge: &Cartridge,
    ) -> Result<Vec<AssetView>, Error> {
        if !cartridge.is_current(document) {
            return Err(Error::Unavailable("NES cartridge analysis is stale"));
        }
        self.validate_backgrounds()?;
        if self.resources.len() > MAX_RESOURCES {
            return Err(Error::Unavailable(
                "NES asset profile has too many resources",
            ));
        }
        if self.name.is_empty()
            || self.name.len() > 80
            || self.name.chars().any(crate::encoding::is_display_control)
        {
            return Err(Error::Unavailable("NES asset profile name is invalid"));
        }
        if self.version != 1
            || cartridge.mapper != Some(self.identity.mapper)
            || cartridge.prg.declared != self.identity.prg_rom_bytes
            || cartridge.chr.declared != self.identity.chr_rom_bytes
            || self.identity.marker_bytes.is_empty()
            || self.identity.marker_bytes.len() > 32
        {
            return Err(Error::Unavailable(
                "NES asset profile identity does not match",
            ));
        }
        let marker_bank = cartridge
            .bank_range(AddressDomain::PrgBank, self.identity.marker_bank)
            .ok_or(Error::Unavailable(
                "NES asset profile marker bank is unavailable",
            ))?;
        let marker_end = u64::from(self.identity.marker_offset)
            .checked_add(self.identity.marker_bytes.len() as u64)
            .ok_or(Error::Unavailable(
                "NES asset profile marker range overflow",
            ))?;
        if marker_end > marker_bank.len {
            return Err(Error::Unavailable(
                "NES asset profile marker is outside its bank",
            ));
        }
        let marker_offset = marker_bank
            .offset
            .get()
            .checked_add(u64::from(self.identity.marker_offset))
            .ok_or(Error::Unavailable(
                "NES asset profile marker offset overflow",
            ))?;
        let mut marker = vec![0; self.identity.marker_bytes.len()];
        if document.read_at(FileOffset::new(marker_offset), &mut marker)? != marker.len()
            || marker != self.identity.marker_bytes
        {
            return Err(Error::Unavailable(
                "NES asset profile marker does not match",
            ));
        }
        for background in &self.backgrounds {
            if cartridge
                .bank_range(AddressDomain::ChrBank, background.chr_bank)
                .is_none()
            {
                return Err(Error::Unavailable(
                    "Profile background needs a complete physical CHR bank",
                ));
            }
        }
        let revision = document.revision()?;
        let mut views = Vec::with_capacity(self.resources.len());
        let mut names = HashSet::new();
        for resource in &self.resources {
            if resource.name.is_empty()
                || resource.name.len() > 80
                || resource
                    .name
                    .chars()
                    .any(crate::encoding::is_display_control)
                || !names.insert(&resource.name)
            {
                return Err(Error::Unavailable(
                    "NES asset resource name is invalid or duplicated",
                ));
            }
            let range = cartridge
                .bank_range(AddressDomain::PrgBank, resource.prg_bank)
                .ok_or(Error::Unavailable(
                    "NES asset source bank is incomplete or unavailable",
                ))?;
            let length = resource.kind.byte_len();
            let end = u64::from(resource.bank_offset)
                .checked_add(length)
                .ok_or(Error::Unavailable("NES asset range overflow"))?;
            if length == 0 || end > range.len || length > 1024 {
                return Err(Error::Unavailable("NES asset extends outside its PRG bank"));
            }
            let offset = range
                .offset
                .get()
                .checked_add(u64::from(resource.bank_offset))
                .ok_or(Error::Unavailable("NES asset offset overflow"))?;
            let view = AssetView {
                revision: revision.clone(),
                context: cartridge.context,
                name: resource.name.clone(),
                kind: resource.kind.clone(),
                bank: resource.prg_bank,
                offset: FileOffset::new(offset),
                len: length,
            };
            if matches!(view.kind, AssetKind::RlePairs { .. }) {
                view.decoded(document)?;
            }
            views.push(view);
        }
        Ok(views)
    }
}

impl AssetView {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn kind(&self) -> &AssetKind {
        &self.kind
    }

    #[must_use]
    pub const fn bank(&self) -> u64 {
        self.bank
    }

    #[must_use]
    pub const fn source(&self) -> super::FileRange {
        super::FileRange {
            offset: self.offset,
            len: self.len,
        }
    }

    pub fn read<S: ByteSource>(&self, document: &mut Document<S>) -> Result<Vec<u8>, Error> {
        if !self.revision.matches(document) {
            return Err(Error::Unavailable(
                "NES asset view is stale; reopen the profile",
            ));
        }
        if !(1..=1024).contains(&self.len) || self.len != self.kind.byte_len() {
            return Err(Error::Unavailable("Invalid NES asset view length"));
        }
        let mut bytes = vec![0; self.len as usize];
        if document.read_at(self.offset, &mut bytes)? != bytes.len() {
            return Err(Error::Unavailable("NES asset bytes are incomplete"));
        }
        Ok(bytes)
    }

    /// Decode only transformations explicitly declared by the selected profile.
    /// The original encoded bytes always remain available through read().
    pub fn decoded<S: ByteSource>(&self, document: &mut Document<S>) -> Result<Vec<u8>, Error> {
        let AssetKind::RlePairs { decoded_length, .. } = self.kind else {
            return Err(Error::Unavailable(
                "This asset has no declared decoding transformation",
            ));
        };
        let limit = usize::from(decoded_length);
        if !(1..=1024).contains(&limit) || !self.len.is_multiple_of(2) {
            return Err(Error::Unavailable(
                "Invalid NES RLE encoded or decoded length",
            ));
        }
        let bytes = self.read(document)?;
        let mut decoded = Vec::with_capacity(limit);
        for &[count, value] in bytes.as_chunks::<2>().0 {
            let count = usize::from(count);
            if count == 0 || count > limit - decoded.len() {
                return Err(Error::Unavailable("Invalid NES RLE run length"));
            }
            decoded.resize(decoded.len() + count, value);
        }
        if decoded.len() != limit {
            return Err(Error::Unavailable(
                "NES RLE output does not match the declared length",
            ));
        }
        Ok(decoded)
    }

    pub fn nametable_cell<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        x: u8,
        y: u8,
    ) -> Result<NametableCell, Error> {
        if self.kind != AssetKind::Nametable || x >= 32 || y >= 30 {
            return Err(Error::Unavailable("Nametable cell is unavailable"));
        }
        let bytes = self.read(document)?;
        NametableCell::read(&bytes, x, y).ok_or(Error::Unavailable("Nametable cell is unavailable"))
    }

    pub fn pointer_targets<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        cartridge: &Cartridge,
        context: BankContext,
    ) -> Result<Vec<Mapping>, Error> {
        if !cartridge.is_current(document)
            || context != self.context
            || cartridge.context != self.context
        {
            return Err(Error::Unavailable("NES pointer mapping is stale"));
        }
        if !matches!(self.kind, AssetKind::PointerTable { .. }) {
            return Err(Error::Unavailable("Asset is not a pointer table"));
        }
        let bytes = self.read(document)?;
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| cartridge.cpu(context, u16::from_le_bytes(*pair)))
            .collect())
    }

    pub fn byte_offset(&self, index: u64) -> Result<FileOffset, Error> {
        self.offset
            .get()
            .checked_add(index)
            .filter(|_| index < self.len)
            .map(FileOffset::new)
            .ok_or(Error::Unavailable(
                "NES asset byte is outside the declared resource",
            ))
    }

    pub fn preview_byte<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        index: u64,
        value: u8,
    ) -> Result<AssetByteEdit, Error> {
        if matches!(self.kind, AssetKind::RlePairs { .. }) {
            return Err(Error::Unavailable(
                "RLE edit unavailable without a qualified inverse",
            ));
        }
        let offset = self.byte_offset(index)?;
        let bytes = self.read(document)?;
        Ok(AssetByteEdit {
            revision: self.revision.clone(),
            context: self.context,
            offset,
            before: bytes[index as usize],
            after: value,
        })
    }
}

#[derive(Clone, Debug)]
pub struct AssetByteEdit {
    revision: DocumentRevision,
    pub(crate) context: super::BankContext,
    offset: FileOffset,
    before: u8,
    after: u8,
}

impl AssetByteEdit {
    #[must_use]
    pub const fn offset(&self) -> FileOffset {
        self.offset
    }

    #[must_use]
    pub const fn before(&self) -> u8 {
        self.before
    }

    #[must_use]
    pub const fn after(&self) -> u8 {
        self.after
    }

    pub(crate) fn checked_replacement<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<LiteralReplacement>, Error> {
        if !self.revision.matches(document) {
            return Err(Error::Unavailable("NES asset edit review is stale"));
        }
        let mut current = [0];
        if document.read_at(self.offset, &mut current)? != 1 || current[0] != self.before {
            return Err(Error::Unavailable("NES asset byte changed since review"));
        }
        Ok((self.before != self.after).then(|| LiteralReplacement {
            offset: self.offset,
            removed: 1,
            bytes: vec![self.after],
        }))
    }
}
