//! Explicit static background relationships. Each preview combines one
//! nametable, its attributes, one declared palette and one 4 KiB pattern table.

use super::{AddressDomain, AssetKind, AssetProfile, Cartridge, NametableCell, Tile};
use crate::{ByteSource, Document, Error, FileOffset};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundSpec {
    pub nametable: String,
    pub palette: String,
    pub chr_bank: u64,
    pub pattern_table: u8,
}

#[derive(Clone, Debug)]
pub struct BackgroundPreview {
    pub spec: BackgroundSpec,
    pub pattern_source: FileOffset,
    pub palette_source: FileOffset,
    patterns: Vec<u8>,
    colors: [[u8; 3]; 16],
}

impl AssetProfile {
    pub(super) fn validate_backgrounds(&self) -> Result<(), Error> {
        if self.backgrounds.len() > 128
            || self.resources.len() > 128
            || (!self.backgrounds.is_empty() || !self.preview_rgb.is_empty())
                && self.preview_rgb.len() != 64
        {
            return Err(Error::Unavailable(
                "NES backgrounds need 64 explicit preview RGB values and at most 128 maps",
            ));
        }
        let mut names = HashSet::new();
        for spec in &self.backgrounds {
            let resource = |name: &str, kind| {
                self.resources
                    .iter()
                    .any(|r| r.name == name && r.kind == kind)
            };
            if spec.pattern_table > 1
                || !names.insert(&spec.nametable)
                || !resource(&spec.nametable, AssetKind::Nametable)
                || !resource(&spec.palette, AssetKind::Palette)
            {
                return Err(Error::Unavailable(
                    "Invalid NES nametable, palette or pattern table association",
                ));
            }
        }
        Ok(())
    }

    pub fn background<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        cartridge: &Cartridge,
        name: &str,
    ) -> Result<Option<BackgroundPreview>, Error> {
        let Some(spec) = self.backgrounds.iter().find(|spec| spec.nametable == name) else {
            return Ok(None);
        };
        let views = self.resolve(document, cartridge)?;
        let palette = views
            .iter()
            .find(|view| view.name == spec.palette)
            .ok_or(Error::Unavailable("Missing background palette"))?;
        let indices = palette.read(document)?;
        let colors = std::array::from_fn(|i| self.preview_rgb[usize::from(indices[i] & 0x3f)]);
        let range = cartridge
            .bank_range(AddressDomain::ChrBank, spec.chr_bank)
            .ok_or(Error::Unavailable("Missing pattern table bank"))?;
        let pattern_source = range
            .offset
            .get()
            .checked_add(u64::from(spec.pattern_table) * 4096)
            .map(FileOffset::new)
            .ok_or(Error::Unavailable("Pattern table source overflow"))?;
        let mut patterns = vec![0; 4096];
        if document.read_at(pattern_source, &mut patterns)? != patterns.len() {
            return Err(Error::Unavailable("Truncated background pattern table"));
        }
        Ok(Some(BackgroundPreview {
            spec: spec.clone(),
            pattern_source,
            palette_source: palette.offset,
            patterns,
            colors,
        }))
    }
}

impl BackgroundPreview {
    /// Index zero always uses the shared background color.
    #[must_use]
    pub fn swatches(&self, cell: NametableCell) -> Option<[[u8; 3]; 4]> {
        if cell.palette >= 4 {
            return None;
        }
        let start = usize::from(cell.palette) * 4;
        Some([
            self.colors[0],
            self.colors[start + 1],
            self.colors[start + 2],
            self.colors[start + 3],
        ])
    }

    /// The caller can render individual cells without reading a ROM per pixel.
    #[must_use]
    pub fn tile(&self, id: u8) -> Tile {
        let start = usize::from(id) * 16;
        let mut planes = [0; 16];
        planes.copy_from_slice(&self.patterns[start..start + 16]);
        Tile { planes }
    }
}
