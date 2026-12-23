//! The 17 rows of the header editor and the three fields that it can change
//! without touching the layout of the sections. Bits that share byte 6 have
//! rows of their own.

use crate::cartridge::{Cartridge, MapperProfile, Mirroring, Version};

pub const ROWS: usize = 17;
pub const MIRROR: usize = 6;
pub const BATTERY: usize = 7;
pub const TIMING: usize = 13;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Mirroring,
    Battery,
    Timing,
}

impl Field {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mirroring => "Mirroring",
            Self::Battery => "Battery",
            Self::Timing => "Timing",
        }
    }

    pub const fn options(self) -> &'static [&'static str] {
        match self {
            Self::Mirroring => &["Horizontal", "Vertical"],
            Self::Battery => &["No", "Yes"],
            Self::Timing => &["NTSC", "PAL", "Multi-region", "Dendy"],
        }
    }

    /// The header byte, the bits of the field in it and their shift.
    const fn bits(self) -> (usize, u8, u8) {
        match self {
            Self::Mirroring => (6, 1, 0),
            Self::Battery => (6, 2, 1),
            Self::Timing => (12, 3, 0),
        }
    }

    pub const fn value(self, cartridge: &Cartridge) -> u8 {
        let (byte, mask, shift) = self.bits();
        (cartridge.header[byte] & mask) >> shift
    }
}

/// The header byte of a row.
pub const fn byte(row: usize) -> usize {
    if row <= MIRROR { row } else { row - 1 }
}

/// The field that a row edits.
pub fn field(row: usize, cartridge: &Cartridge) -> Option<Field> {
    match row {
        MIRROR => Some(Field::Mirroring),
        BATTERY => Some(Field::Battery),
        TIMING if cartridge.version == Version::Nes2 => Some(Field::Timing),
        _ => None,
    }
}

/// The name of a row and what its byte means, if it says so alone.
pub fn describe(row: usize, cartridge: &Cartridge) -> (&'static str, &'static str) {
    const COMMON: [&str; 8] = [
        "Signature / N",
        "Signature / E",
        "Signature / S",
        "Signature / EOF",
        "PRG-ROM size, low byte",
        "CHR-ROM size, low byte",
        "Mapper, mirroring, trainer, battery",
        "Mapper, format, console",
    ];
    const INES: [&str; 8] = [
        "PRG-RAM size",
        "TV system",
        "Unofficial flags",
        "Padding",
        "Padding",
        "Padding",
        "Padding",
        "Padding",
    ];
    const NES2: [&str; 8] = [
        "Submapper and upper mapper bits",
        "PRG-ROM and CHR-ROM size extensions",
        "PRG-RAM and NVRAM",
        "CHR-RAM and NVRAM",
        "CPU / PPU timing",
        "Console details",
        "Miscellaneous ROM count",
        "Default expansion device",
    ];
    match field(row, cartridge) {
        Some(Field::Mirroring) => ("Mirroring", cartridge.mirroring.label()),
        Some(Field::Battery) => ("Battery", if cartridge.battery { "yes" } else { "no" }),
        Some(Field::Timing) => ("CPU / PPU timing", cartridge.timing_label()),
        None => {
            let at = byte(row);
            let name = match (at.checked_sub(8), cartridge.version) {
                (None, _) => COMMON[at],
                (Some(at), Version::INes) => INES[at],
                (Some(at), Version::Nes2) => NES2[at],
            };
            (name, "")
        }
    }
}

/// A new value for one field, before the user reviews it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeaderEdit {
    pub field: Field,
    pub offset: u64,
    pub before: u8,
    pub after: u8,
}

impl HeaderEdit {
    pub fn new(cartridge: &Cartridge, field: Field, value: u8) -> Result<Self, String> {
        if cartridge.profile == MapperProfile::Unqualified {
            return Err("Header edits require a qualified NES board layout".into());
        }
        let nes2 = cartridge.version == Version::Nes2;
        let nvram = cartridge.prg_nvram.is_some() || cartridge.chr_nvram.is_some();
        let safe = match field {
            Field::Mirroring => value <= 1 && cartridge.mirroring != Mirroring::FourScreen,
            Field::Battery if nes2 && value <= 1 && (value == 1) != nvram => {
                return Err("Battery flag must match the declared NVRAM on this board".into());
            }
            Field::Battery => value <= 1,
            Field::Timing => value <= 3 && nes2,
        };
        if !safe {
            return Err("NES header field or value cannot be edited safely".into());
        }
        let (byte, mask, shift) = field.bits();
        let before = cartridge.header[byte];
        Ok(Self {
            field,
            offset: byte as u64,
            before,
            after: (before & !mask) | ((value << shift) & mask),
        })
    }
}
