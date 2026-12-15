//! Checked NES cartridge metadata and explicitly qualified bank mappings.
//!
//! CPU and PPU addresses are never placed in the executable's flat region map.
//! A bank selection is an analyst's context, not a claim about runtime state.

use super::{
    BinaryFormat, Endian, Executable, FileRange, FormatError, Machine, Reader, StructureKind,
    StructureRecord, StructureStatus,
};
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset};
use serde::Serialize;

mod assets;
mod background;
pub use background::{BackgroundPreview, BackgroundSpec};
mod disasm;
mod header_edit;
mod tiles;
pub use assets::{
    AssetByteEdit, AssetKind, AssetProfile, AssetView, NametableCell, ProfileIdentity, ResourceSpec,
};
pub use disasm::{CpuInstruction, CpuInstructionStatus, CpuRow, decode_2a03};
pub use header_edit::{HeaderEdit, HeaderEditField};
pub use tiles::{PixelSource, Tile, TileEdit};
mod records;
pub use records::{CartridgeRecord, CartridgeSnapshot, RecordKind, SourceRange};

const HEADER_LEN: u64 = 16;
const TRAINER_LEN: u64 = 512;
const PRG_BANK_LEN: u64 = 16 * 1024;
const CHR_BANK_LEN: u64 = 8 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Version {
    #[serde(rename = "ines")]
    INes,
    #[serde(rename = "nes2")]
    Nes2,
}

impl Version {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::INes => "iNES",
            Self::Nes2 => "NES 2.0",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MapperProfile {
    Nrom,
    Uxrom,
    Cnrom,
    Unqualified,
}

impl MapperProfile {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nrom => "NROM fixed/mirrored",
            Self::Uxrom => "UxROM selected PRG / fixed last PRG",
            Self::Cnrom => "CNROM fixed PRG / selected CHR",
            Self::Unqualified => "unqualified mapper or variant",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mirroring {
    Horizontal,
    Vertical,
    FourScreen,
}

impl Mirroring {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::FourScreen => "four-screen",
        }
    }
}

/// A declared section and the exact part present in the logical document.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Span {
    pub start: u64,
    pub declared: u64,
    pub available: u64,
}

impl Span {
    #[must_use]
    pub fn file_range(self) -> Option<FileRange> {
        (self.available > 0).then_some(FileRange {
            offset: FileOffset::new(self.start),
            len: self.available,
        })
    }

    #[must_use]
    pub const fn complete(self) -> bool {
        self.available == self.declared
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct BankContext {
    /// Explicit analyst selection for UxROM's lower CPU window.
    pub prg: Option<u64>,
    /// Explicit analyst selection for CNROM's pattern-table window.
    pub chr: Option<u64>,
    /// Incremented by the caller when either selection changes.
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressDomain {
    File,
    PrgBank,
    ChrBank,
    Cpu,
    Ppu,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingStatus {
    Fixed,
    Selected,
    Unresolved,
    Ram,
    Io,
    Missing,
    Unqualified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Mapping {
    pub domain: AddressDomain,
    pub address: u64,
    pub bank: Option<u64>,
    pub file: Option<FileOffset>,
    pub status: MappingStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Vector {
    pub name: &'static str,
    pub source: FileOffset,
    pub address: u16,
    pub target: Mapping,
}

/// Immutable container facts. No mutable mapper register is inferred from bytes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Cartridge {
    #[serde(skip)]
    revision: DocumentRevision,
    // Captured by reviewed edits so switching away and back retires them.
    #[serde(skip)]
    pub(crate) context: BankContext,
    pub generation: u64,
    pub header: [u8; 16],
    #[serde(skip)]
    vector_words: [Option<u16>; 3],
    pub version: Version,
    /// `None` if legacy padding makes the upper mapper bits untrustworthy.
    pub mapper: Option<u16>,
    pub submapper: Option<u8>,
    pub profile: MapperProfile,
    pub mirroring: Mirroring,
    pub battery: bool,
    pub console: u8,
    pub timing: Option<u8>,
    pub prg_ram: Option<u64>,
    pub prg_nvram: Option<u64>,
    pub chr_ram: Option<u64>,
    pub chr_nvram: Option<u64>,
    pub trainer: Option<Span>,
    pub prg: Span,
    pub chr: Span,
    pub trailing: Option<Span>,
    pub miscellaneous_roms: Option<u8>,
    pub legacy_padding: bool,
}

impl Cartridge {
    #[must_use]
    pub fn is_current<S: ByteSource>(&self, document: &Document<S>) -> bool {
        self.revision.matches(document)
    }

    /// Decode the stored vector words and map their CPU targets under the
    /// caller's current explicit bank selection. Missing bytes stay absent.
    pub fn vectors<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        context: BankContext,
    ) -> Result<Option<[Vector; 3]>, Error> {
        if !self.is_current(document) {
            return Err(Error::Unavailable("NES vector analysis is stale"));
        }
        let [Some(nmi), Some(reset), Some(irq)] = self.vector_entries(context) else {
            return Ok(None);
        };
        Ok(Some([nmi, reset, irq]))
    }

    /// One record per complete word, including a partially truncated vector area.
    #[must_use]
    pub fn vector_entries(&self, context: BankContext) -> [Option<Vector>; 3] {
        std::array::from_fn(|index| {
            let address = self.vector_words[index]?;
            let source = self.cpu(context, 0xFFFA + index as u16 * 2).file?;
            Some(Vector {
                name: ["NMI", "Reset", "IRQ/BRK"][index],
                source,
                address,
                target: self.cpu(context, address),
            })
        })
    }

    #[must_use]
    pub const fn console_label(&self) -> &'static str {
        match self.console {
            0 => "NES/Famicom",
            1 => "Vs. System (variant not mapped)",
            2 => "PlayChoice-10 (variant not mapped)",
            _ => "extended console type (variant not mapped)",
        }
    }

    #[must_use]
    pub const fn timing_label(&self) -> &'static str {
        match self.timing {
            Some(0) => "NTSC",
            Some(1) => "PAL",
            Some(2) => "multiple-region",
            Some(3) => "Dendy",
            _ => "unspecified",
        }
    }

    #[must_use]
    pub const fn prg_bank_count(&self) -> u64 {
        self.prg.declared / PRG_BANK_LEN
    }

    #[must_use]
    pub const fn chr_bank_count(&self) -> u64 {
        self.chr.declared / CHR_BANK_LEN
    }

    /// Rejects an out-of-range explicit selection without changing context.
    pub fn select_prg(&self, context: &mut BankContext, bank: u64) -> Result<(), &'static str> {
        if self.profile != MapperProfile::Uxrom || bank >= self.prg_bank_count() {
            return Err("PRG bank is unavailable in this mapper profile");
        }
        if context.prg != Some(bank) {
            let revision = context
                .revision
                .checked_add(1)
                .ok_or("bank context exhausted")?;
            context.prg = Some(bank);
            context.revision = revision;
        }
        Ok(())
    }

    /// Rejects an out-of-range explicit selection without changing context.
    pub fn select_chr(&self, context: &mut BankContext, bank: u64) -> Result<(), &'static str> {
        if self.profile != MapperProfile::Cnrom || bank >= self.chr_bank_count() {
            return Err("CHR bank is unavailable in this mapper profile");
        }
        if context.chr != Some(bank) {
            let revision = context
                .revision
                .checked_add(1)
                .ok_or("bank context exhausted")?;
            context.chr = Some(bank);
            context.revision = revision;
        }
        Ok(())
    }

    /// Maps one CPU address only when this cartridge profile and selected bank
    /// provide a unique physical byte. RAM, I/O and missing bytes stay explicit.
    #[must_use]
    pub fn cpu(&self, context: BankContext, address: u16) -> Mapping {
        let address = u64::from(address);
        let unresolved = |status| Mapping {
            domain: AddressDomain::Cpu,
            address,
            bank: None,
            file: None,
            status,
        };
        if address < 0x2000 {
            return unresolved(MappingStatus::Ram);
        }
        if (0x6000..0x8000).contains(&address) {
            return unresolved(
                if self.prg_ram.unwrap_or(0) > 0 || self.prg_nvram.unwrap_or(0) > 0 {
                    MappingStatus::Ram
                } else {
                    MappingStatus::Unresolved
                },
            );
        }
        if address < 0x8000 {
            return unresolved(MappingStatus::Io);
        }
        let upper = address >= 0xC000;
        let (bank, status) = match self.profile {
            MapperProfile::Nrom | MapperProfile::Cnrom => {
                let bank = if upper && self.prg_bank_count() == 2 {
                    1
                } else {
                    0
                };
                (Some(bank), MappingStatus::Fixed)
            }
            MapperProfile::Uxrom if upper => {
                (self.prg_bank_count().checked_sub(1), MappingStatus::Fixed)
            }
            MapperProfile::Uxrom => (context.prg, MappingStatus::Selected),
            MapperProfile::Unqualified => return unresolved(MappingStatus::Unqualified),
        };
        let Some(bank) = bank else {
            return unresolved(MappingStatus::Unresolved);
        };
        let offset = address & (PRG_BANK_LEN - 1);
        self.map_bank(
            AddressDomain::Cpu,
            address,
            (self.prg, PRG_BANK_LEN),
            bank,
            offset,
            status,
        )
    }

    /// Resolve a PRG file byte into the selected CPU window. Mirrored NROM
    /// bytes can have two valid CPU addresses; the caller retains which window
    /// it is inspecting instead of claiming a unique runtime address.
    #[must_use]
    pub fn file_cpu(
        &self,
        context: BankContext,
        file: FileOffset,
        upper_first: bool,
    ) -> Option<u16> {
        let relative = file.get().checked_sub(self.prg.start)?;
        if relative >= self.prg.available {
            return None;
        }
        let within = u16::try_from(relative % PRG_BANK_LEN).ok()?;
        let lower = 0x8000u16.checked_add(within)?;
        let upper = 0xC000u16.checked_add(within)?;
        let candidates = if upper_first {
            [upper, lower]
        } else {
            [lower, upper]
        };
        candidates
            .into_iter()
            .find(|&cpu| self.cpu(context, cpu).file == Some(file))
    }

    /// PPU $0000-$1FFF is CHR; nametable and palette RAM are not ROM bytes.
    #[must_use]
    pub fn ppu(&self, context: BankContext, address: u16) -> Mapping {
        let address = u64::from(address);
        let unresolved = |status| Mapping {
            domain: AddressDomain::Ppu,
            address,
            bank: None,
            file: None,
            status,
        };
        if address >= 0x4000 {
            return unresolved(MappingStatus::Unqualified);
        }
        if address >= 0x2000 {
            return unresolved(MappingStatus::Ram);
        }
        if self.chr.declared == 0 {
            return unresolved(
                if self.chr_ram.unwrap_or(0) > 0 || self.chr_nvram.unwrap_or(0) > 0 {
                    MappingStatus::Ram
                } else if self.version == Version::INes {
                    MappingStatus::Unresolved
                } else {
                    MappingStatus::Missing
                },
            );
        }
        let (bank, status) = match self.profile {
            MapperProfile::Nrom | MapperProfile::Uxrom => (Some(0), MappingStatus::Fixed),
            MapperProfile::Cnrom if self.chr_bank_count() == 1 => (Some(0), MappingStatus::Fixed),
            MapperProfile::Cnrom => (context.chr, MappingStatus::Selected),
            MapperProfile::Unqualified => return unresolved(MappingStatus::Unqualified),
        };
        let Some(bank) = bank else {
            return unresolved(MappingStatus::Unresolved);
        };
        self.map_bank(
            AddressDomain::Ppu,
            address,
            (self.chr, CHR_BANK_LEN),
            bank,
            address,
            status,
        )
    }

    fn map_bank(
        &self,
        domain: AddressDomain,
        address: u64,
        source: (Span, u64),
        bank: u64,
        offset: u64,
        status: MappingStatus,
    ) -> Mapping {
        let (span, bank_len) = source;
        let physical = bank
            .checked_mul(bank_len)
            .and_then(|start| start.checked_add(offset))
            .filter(|offset| *offset < span.available)
            .and_then(|offset| span.start.checked_add(offset))
            .map(FileOffset::new);
        Mapping {
            domain,
            address,
            bank: Some(bank),
            file: physical,
            status: if physical.is_some() {
                status
            } else {
                MappingStatus::Missing
            },
        }
    }

    /// Exact bytes of one complete physical PRG or CHR bank, if present.
    #[must_use]
    pub fn bank_range(&self, domain: AddressDomain, bank: u64) -> Option<FileRange> {
        let (span, bank_len) = match domain {
            AddressDomain::PrgBank => (self.prg, PRG_BANK_LEN),
            AddressDomain::ChrBank => (self.chr, CHR_BANK_LEN),
            _ => return None,
        };
        let offset = bank.checked_mul(bank_len)?;
        if offset.checked_add(bank_len)? > span.available {
            return None;
        }
        Some(FileRange {
            offset: FileOffset::new(span.start.checked_add(offset)?),
            len: bank_len,
        })
    }
}

fn ram_size(shift: u8) -> Option<u64> {
    (shift != 0).then_some(64_u64 << shift)
}

fn rom_size(lsb: u8, msb: u8, unit: u64) -> Option<u64> {
    if msb != 0x0F {
        (u64::from(msb) << 8 | u64::from(lsb)).checked_mul(unit)
    } else {
        let exponent = u32::from(lsb >> 2);
        let multiplier = u64::from((lsb & 3) * 2 + 1);
        (1_u64.checked_shl(exponent)?).checked_mul(multiplier)
    }
}

fn available_span(start: u64, declared: u64, len: u64) -> Span {
    Span {
        start,
        declared,
        available: len.saturating_sub(start).min(declared),
    }
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    generation: u64,
) -> Result<Executable, FormatError> {
    let header = reader.read::<16>(0)?;
    if header[..4] != *b"NES\x1a" {
        return Err(reader.invalid("invalid NES cartridge signature", 0));
    }
    let version = if header[7] & 0x0C == 0x08 {
        Version::Nes2
    } else {
        Version::INes
    };
    let legacy_padding = version == Version::INes && header[11..].iter().any(|byte| *byte != 0);
    let mapper = if legacy_padding {
        None
    } else {
        Some(
            u16::from(header[6] >> 4)
                | u16::from(header[7] & 0xF0)
                | if version == Version::Nes2 {
                    u16::from(header[8] & 0x0F) << 8
                } else {
                    0
                },
        )
    };
    let submapper = (version == Version::Nes2).then_some(header[8] >> 4);
    let (prg_size, chr_size) = if version == Version::Nes2 {
        (
            rom_size(header[4], header[9] & 0x0F, PRG_BANK_LEN),
            rom_size(header[5], header[9] >> 4, CHR_BANK_LEN),
        )
    } else {
        (
            Some(u64::from(header[4]) * PRG_BANK_LEN),
            Some(u64::from(header[5]) * CHR_BANK_LEN),
        )
    };
    let prg_size = prg_size.ok_or_else(|| reader.invalid("PRG-ROM size overflow", 4))?;
    let chr_size = chr_size.ok_or_else(|| reader.invalid("CHR-ROM size overflow", 5))?;
    let trainer_size = if header[6] & 4 != 0 { TRAINER_LEN } else { 0 };
    let prg_start = HEADER_LEN
        .checked_add(trainer_size)
        .ok_or_else(|| reader.invalid("trainer offset overflow", 6))?;
    let chr_start = prg_start
        .checked_add(prg_size)
        .ok_or_else(|| reader.invalid("PRG-ROM end overflow", 4))?;
    let declared_end = chr_start
        .checked_add(chr_size)
        .ok_or_else(|| reader.invalid("CHR-ROM end overflow", 5))?;
    let len = reader.slice.len;
    let trainer = (trainer_size > 0).then(|| available_span(HEADER_LEN, trainer_size, len));
    let prg = available_span(prg_start, prg_size, len);
    let chr = available_span(chr_start, chr_size, len);
    let trailing =
        (declared_end < len).then(|| available_span(declared_end, len - declared_end, len));
    let mirroring = if header[6] & 8 != 0 {
        Mirroring::FourScreen
    } else if header[6] & 1 != 0 {
        Mirroring::Vertical
    } else {
        Mirroring::Horizontal
    };
    let (prg_ram, prg_nvram, chr_ram, chr_nvram, timing, miscellaneous_roms) =
        if version == Version::Nes2 {
            (
                ram_size(header[10] & 15),
                ram_size(header[10] >> 4),
                ram_size(header[11] & 15),
                ram_size(header[11] >> 4),
                Some(header[12] & 3),
                Some(header[14] & 3),
            )
        } else {
            (
                (!legacy_padding && header[8] != 0).then_some(u64::from(header[8]) * CHR_BANK_LEN),
                None,
                None,
                None,
                (!legacy_padding && header[9] & !1 == 0).then_some(header[9] & 1),
                None,
            )
        };
    let prg_banks = prg_size / PRG_BANK_LEN;
    let chr_banks = chr_size / CHR_BANK_LEN;
    let profile = if submapper.is_some_and(|submapper| submapper != 0)
        || header[7] & 3 != 0
        || (version == Version::INes && header[7] & 0x0C != 0)
    {
        MapperProfile::Unqualified
    } else {
        match mapper {
            Some(0)
                if prg_size.is_multiple_of(PRG_BANK_LEN)
                    && chr_size.is_multiple_of(CHR_BANK_LEN)
                    && (1..=2).contains(&prg_banks)
                    && chr_banks <= 1 =>
            {
                MapperProfile::Nrom
            }
            Some(2)
                if prg_size.is_multiple_of(PRG_BANK_LEN)
                    && (2..=256).contains(&prg_banks)
                    && chr_size == 0 =>
            {
                MapperProfile::Uxrom
            }
            Some(3)
                if prg_size.is_multiple_of(PRG_BANK_LEN)
                    && chr_size.is_multiple_of(CHR_BANK_LEN)
                    && (1..=2).contains(&prg_banks)
                    && (1..=4).contains(&chr_banks) =>
            {
                MapperProfile::Cnrom
            }
            _ => MapperProfile::Unqualified,
        }
    };
    let cartridge = Cartridge {
        revision: reader.document.revision()?,
        context: BankContext::default(),
        vector_words: [None; 3],
        generation,
        header,
        version,
        mapper,
        submapper,
        profile,
        mirroring,
        battery: header[6] & 2 != 0,
        console: header[7] & 3,
        timing,
        prg_ram,
        prg_nvram,
        chr_ram,
        chr_nvram,
        trainer,
        prg,
        chr,
        trailing,
        miscellaneous_roms,
        legacy_padding,
    };
    let mut image = Executable::new(
        generation,
        BinaryFormat::Nes,
        Machine::Nes6502,
        Endian::Little,
        8,
        reader.slice,
    );
    image.nes = Some(cartridge.clone());
    reader.record(
        &mut image,
        StructureRecord {
            name: format!("{} header", version.label()),
            kind: StructureKind::Cartridge,
            record: reader.range(0, HEADER_LEN)?,
            target: None,
            status: StructureStatus::Interpreted,
            detail: format!(
                "mapper {}; submapper {}; profile {}; mirroring {}; console {}; timing {}; PRG-ROM declared {prg_size} available {}; CHR-ROM declared {chr_size} available {}",
                mapper.map_or_else(|| "uncertain".to_owned(), |mapper| mapper.to_string()),
                submapper.map_or_else(|| "-".to_owned(), |id| id.to_string()),
                profile.label(),
                mirroring.label(),
                cartridge.console_label(),
                cartridge.timing_label(),
                prg.available,
                chr.available,
            ),
        },
    )?;
    const FIELD_NAMES: [&str; 16] = [
        "NES.Signature0",
        "NES.Signature1",
        "NES.Signature2",
        "NES.Signature3",
        "NES.PRG-ROM LSB",
        "NES.CHR-ROM LSB",
        "NES.Flags6",
        "NES.Flags7",
        "NES.Mapper/RAM8",
        "NES.Size9",
        "NES.PRG-RAM10",
        "NES.CHR-RAM11",
        "NES.Timing12",
        "NES.Console13",
        "NES.Misc14",
        "NES.Expansion15",
    ];
    for (offset, (&name, &value)) in FIELD_NAMES.iter().zip(&header).enumerate() {
        reader.field(&mut image, name, u64::from(value), offset as u64, 1)?;
    }
    if let Some(span) = trainer {
        section_record(
            reader,
            &mut image,
            "Trainer",
            6,
            span,
            StructureKind::Cartridge,
        )?;
    }
    section_record(
        reader,
        &mut image,
        "PRG-ROM",
        4,
        prg,
        StructureKind::CartridgeBank,
    )?;
    if chr_size > 0 {
        section_record(
            reader,
            &mut image,
            "CHR-ROM",
            5,
            chr,
            StructureKind::CartridgeBank,
        )?;
    }
    add_bank_records(reader, &mut image, &cartridge)?;
    if let Some(span) = trailing {
        section_record(
            reader,
            &mut image,
            if miscellaneous_roms.unwrap_or(0) > 0 {
                "Miscellaneous ROM (unsplit)"
            } else {
                "Unexplained trailing bytes"
            },
            if version == Version::Nes2 { 14 } else { 15 },
            span,
            StructureKind::Cartridge,
        )?;
    }
    if prg_size == 0 {
        reader.note(
            &mut image,
            "No PRG-ROM declared. CPU vectors are unavailable",
        )?;
    }
    if version == Version::Nes2 {
        if (prg_nvram.is_some() || chr_nvram.is_some()) && !cartridge.battery {
            reader.note(
                &mut image,
                "NES 2.0 declares NVRAM with the battery flag clear",
            )?;
        }
        let console_mask = match cartridge.console {
            1 => 0xff,
            3 => 0x0f,
            _ => 0,
        };
        if header[12] & !3 != 0
            || header[13] & !console_mask != 0
            || header[14] & !3 != 0
            || header[15] & 0x80 != 0
        {
            reader.note(
                &mut image,
                "Reserved NES 2.0 header bits are set. Unknown extensions are preserved",
            )?;
        }
    } else if &header[7..] == b"DiskDude!" {
        reader.note(
            &mut image,
            "DiskDude! signature overlaps iNES mapper and RAM fields",
        )?;
    } else if header[9] & !1 != 0 || header[10] != 0 {
        reader.note(
            &mut image,
            "Nonstandard iNES timing or extension bytes are preserved",
        )?;
    }
    if legacy_padding {
        reader.note(
            &mut image,
            "Nonzero legacy padding: upper mapper bits are not trusted",
        )?;
    }
    if version == Version::INes && header[7] & 0x0C != 0 {
        reader.note(
            &mut image,
            "Nonstandard iNES version bits; header interpretation is qualified",
        )?;
    }
    if !prg.complete() || !chr.complete() || trainer.is_some_and(|span| !span.complete()) {
        reader.note(
            &mut image,
            "Declared cartridge section is truncated; raw bytes remain accessible",
        )?;
    }
    if chr_size == 0 && version == Version::Nes2 && chr_ram.is_none() && chr_nvram.is_none() {
        reader.note(
            &mut image,
            "NES 2.0 declares no CHR-ROM and no CHR-RAM; no CHR backing is inferred",
        )?;
    }
    if profile == MapperProfile::Unqualified {
        reader.note(
            &mut image,
            "Mapper/submapper or bank layout is unqualified; CPU/PPU targets remain unresolved",
        )?;
    }
    if miscellaneous_roms.is_some_and(|count| count > 0) && trailing.is_none() {
        reader.note(
            &mut image,
            "Miscellaneous ROM count is declared but no trailing bytes are available",
        )?;
    }
    add_vectors(reader, &mut image, &cartridge)?;
    Ok(image)
}

fn add_bank_records<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    cartridge: &Cartridge,
) -> Result<(), FormatError> {
    for (domain, label, count, field) in [
        (AddressDomain::PrgBank, "PRG", cartridge.prg_bank_count(), 4),
        (AddressDomain::ChrBank, "CHR", cartridge.chr_bank_count(), 5),
    ] {
        // A declared exponent-size image can have billions of absent banks.
        // Keep the record list bounded and report omissions explicitly.
        let visible = count.min(256);
        for bank in 0..visible {
            let target = cartridge.bank_range(domain, bank);
            reader.record(
                image,
                StructureRecord {
                    name: format!("{label} bank {bank}"),
                    kind: StructureKind::CartridgeBank,
                    record: reader.range(field, 1)?,
                    target,
                    status: if target.is_some() {
                        StructureStatus::Interpreted
                    } else {
                        StructureStatus::Unsupported
                    },
                    detail: format!(
                        "physical {label} bank {bank} of {count}; {}",
                        if target.is_some() {
                            "complete file-backed bytes"
                        } else {
                            "incomplete or absent; inspect raw available bytes"
                        }
                    ),
                },
            )?;
        }
        if count > visible {
            reader.note(image, format!("{label}: {count} banks declared; only the first {visible} have individual records"))?;
        }
    }
    Ok(())
}

fn section_record<S: ByteSource>(
    reader: &Reader<'_, S>,
    image: &mut Executable,
    name: &str,
    header_byte: u64,
    span: Span,
    kind: StructureKind,
) -> Result<(), FormatError> {
    reader.record(
        image,
        StructureRecord {
            name: name.to_owned(),
            kind,
            record: reader.range(header_byte, 1)?,
            target: span.file_range(),
            status: if span.complete() {
                StructureStatus::Interpreted
            } else {
                StructureStatus::Unsupported
            },
            detail: format!(
                "file start {:X}; declared {} bytes; available {} bytes",
                span.start, span.declared, span.available
            ),
        },
    )
}

fn add_vectors<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    cartridge: &Cartridge,
) -> Result<(), FormatError> {
    if cartridge.profile == MapperProfile::Unqualified {
        return Ok(());
    }
    for (index, label) in ["NMI", "Reset", "IRQ/BRK"].into_iter().enumerate() {
        let mapping = cartridge.cpu(BankContext::default(), 0xFFFA + index as u16 * 2);
        let Some(relative) = mapping.file.map(FileOffset::get).filter(|offset| {
            offset
                .checked_add(2)
                .is_some_and(|end| end <= reader.slice.len)
        }) else {
            reader.note(
                image,
                "NMI/reset/IRQ vectors are not fully backed by PRG-ROM",
            )?;
            break;
        };
        let address = u16::from_le_bytes(reader.read::<2>(relative)?);
        if let Some(cart) = &mut image.nes {
            cart.vector_words[index] = Some(address);
        }
        let source = reader.range(relative, 2)?;
        let destination = cartridge.cpu(BankContext::default(), address);
        reader.record(
            image,
            StructureRecord {
                name: format!("{label} vector"),
                kind: StructureKind::CartridgeVector,
                record: source,
                target: destination.file.map(|offset| FileRange { offset, len: 1 }),
                status: if destination.file.is_some() {
                    StructureStatus::Interpreted
                } else {
                    StructureStatus::Unsupported
                },
                detail: format!(
                    "CPU ${address:04X}; source PRG bank {} / target {:?} in the default context",
                    mapping
                        .bank
                        .map_or_else(|| "-".to_owned(), |id| id.to_string()),
                    destination.status,
                ),
            },
        )?;
    }
    Ok(())
}
