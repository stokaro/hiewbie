//! Checked iNES and NES 2.0 metadata and explicitly qualified bank mappings.
//!
//! CPU and PPU addresses are never mixed with file offsets. A bank selection
//! is what the user inspects, not a claim about a running program.

use crate::Source;

pub const HEADER_LEN: u64 = 16;
const TRAINER_LEN: u64 = 512;
pub const PRG_BANK_LEN: u64 = 16 * 1024;
pub const CHR_BANK_LEN: u64 = 8 * 1024;
/// The most banks of one kind with a record of their own. An exponent size
/// can declare billions of absent banks.
const MAX_BANK_RECORDS: u64 = 256;

pub const VECTOR_NAMES: [&str; 3] = ["NMI", "Reset", "IRQ/BRK"];
const VECTORS_AT: u16 = 0xFFFA;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Version {
    INes,
    Nes2,
}

impl Version {
    pub const fn label(self) -> &'static str {
        match self {
            Self::INes => "iNES",
            Self::Nes2 => "NES 2.0",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MapperProfile {
    Nrom,
    Uxrom,
    Cnrom,
    Unqualified,
}

impl MapperProfile {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nrom => "NROM fixed/mirrored",
            Self::Uxrom => "UxROM selected PRG / fixed last PRG",
            Self::Cnrom => "CNROM fixed PRG / selected CHR",
            Self::Unqualified => "unqualified mapper or variant",
        }
    }

    pub const fn board(self) -> &'static str {
        match self {
            Self::Nrom => "NROM",
            Self::Uxrom => "UxROM",
            Self::Cnrom => "CNROM",
            Self::Unqualified => "unqualified",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mirroring {
    Horizontal,
    Vertical,
    FourScreen,
}

impl Mirroring {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::FourScreen => "four-screen",
        }
    }
}

/// Bytes of the document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Range {
    pub offset: u64,
    pub len: u64,
}

/// A declared section and the part of it that the document has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub start: u64,
    pub declared: u64,
    pub available: u64,
}

impl Span {
    fn new(start: u64, declared: u64, len: u64) -> Self {
        Self {
            start,
            declared,
            available: len.saturating_sub(start).min(declared),
        }
    }

    pub const fn complete(self) -> bool {
        self.available == self.declared
    }

    pub fn range(self) -> Option<Range> {
        (self.available > 0).then_some(Range {
            offset: self.start,
            len: self.available,
        })
    }

    /// The part of the section in its unit `index`.
    pub fn part(self, index: u64, unit: u64) -> Option<Self> {
        let relative = index.checked_mul(unit)?;
        let declared = self.declared.checked_sub(relative)?.min(unit);
        (declared > 0).then(|| Self {
            start: self.start + relative,
            declared,
            available: self.available.saturating_sub(relative).min(unit),
        })
    }
}

/// The banks that the user selected.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Banks {
    /// UxROM's lower CPU window.
    pub prg: Option<u64>,
    /// CNROM's pattern table window.
    pub chr: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Domain {
    Prg,
    Chr,
}

impl Domain {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Prg => "PRG",
            Self::Chr => "CHR",
        }
    }

    pub const fn unit(self) -> u64 {
        match self {
            Self::Prg => PRG_BANK_LEN,
            Self::Chr => CHR_BANK_LEN,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MappingStatus {
    Fixed,
    Selected,
    Unresolved,
    Ram,
    Io,
    Missing,
    Unqualified,
}

impl MappingStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Selected => "selected",
            Self::Unresolved => "unresolved",
            Self::Ram => "RAM",
            Self::Io => "I/O",
            Self::Missing => "missing",
            Self::Unqualified => "unqualified",
        }
    }

    /// The name in the structured snapshot and in the index.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Ram => "ram",
            Self::Io => "io",
            _ => self.label(),
        }
    }
}

/// Where a CPU address (`domain` PRG) or a PPU address (`domain` CHR) is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mapping {
    pub domain: Domain,
    pub address: u16,
    pub bank: Option<u64>,
    pub file: Option<u64>,
    pub status: MappingStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Vector {
    pub name: &'static str,
    pub source: u64,
    pub address: u16,
    pub target: Mapping,
}

/// Container facts. No mapper register is inferred from bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cartridge {
    pub header: [u8; 16],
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

/// One row of the structure list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Structure {
    pub name: String,
    /// The bytes of the record itself.
    pub record: Range,
    pub target: Option<Range>,
    /// The target of a vector depends on the selected banks.
    pub vector: Option<usize>,
}

/// A cartridge with what its container says about it.
#[derive(Clone, Debug)]
pub struct Image {
    pub cartridge: Cartridge,
    pub notes: Vec<String>,
    pub structures: Vec<Structure>,
}

fn ram_size(shift: u8) -> Option<u64> {
    (shift != 0).then_some(64_u64 << shift)
}

fn rom_size(lsb: u8, msb: u8, unit: u64) -> Option<u64> {
    if msb != 0x0F {
        ((u64::from(msb) << 8) | u64::from(lsb)).checked_mul(unit)
    } else {
        let exponent = u32::from(lsb >> 2);
        let multiplier = u64::from((lsb & 3) * 2 + 1);
        1_u64.checked_shl(exponent)?.checked_mul(multiplier)
    }
}

fn board(
    version: Version,
    header: &[u8; 16],
    mapper: Option<u16>,
    submapper: Option<u8>,
    prg: u64,
    chr: u64,
) -> MapperProfile {
    if submapper.is_some_and(|submapper| submapper != 0)
        || header[7] & 3 != 0
        || (version == Version::INes && header[7] & 0x0C != 0)
    {
        return MapperProfile::Unqualified;
    }
    let prg_banks = prg / PRG_BANK_LEN;
    let chr_banks = chr / CHR_BANK_LEN;
    let whole = prg.is_multiple_of(PRG_BANK_LEN) && chr.is_multiple_of(CHR_BANK_LEN);
    match mapper {
        Some(0) if whole && (1..=2).contains(&prg_banks) && chr_banks <= 1 => MapperProfile::Nrom,
        Some(2) if whole && (2..=256).contains(&prg_banks) && chr == 0 => MapperProfile::Uxrom,
        Some(3) if whole && (1..=2).contains(&prg_banks) && (1..=4).contains(&chr_banks) => {
            MapperProfile::Cnrom
        }
        _ => MapperProfile::Unqualified,
    }
}

impl Cartridge {
    fn parse(source: &mut dyn Source) -> Result<Self, String> {
        let len = source.len();
        let mut header = [0; 16];
        if len < HEADER_LEN {
            return Err("The cartridge header is truncated".into());
        }
        source.read(0, &mut header)?;
        if header[..4] != *b"NES\x1a" {
            return Err("No iNES or NES 2.0 signature".into());
        }
        let version = if header[7] & 0x0C == 0x08 {
            Version::Nes2
        } else {
            Version::INes
        };
        let nes2 = version == Version::Nes2;
        let legacy_padding = !nes2 && header[11..].iter().any(|byte| *byte != 0);
        let mapper = (!legacy_padding).then(|| {
            u16::from(header[6] >> 4)
                | u16::from(header[7] & 0xF0)
                | if nes2 {
                    u16::from(header[8] & 0x0F) << 8
                } else {
                    0
                }
        });
        let submapper = nes2.then_some(header[8] >> 4);
        let (prg_msb, chr_msb) = if nes2 {
            (header[9] & 0x0F, header[9] >> 4)
        } else {
            (0, 0)
        };
        let prg_size = rom_size(header[4], prg_msb, PRG_BANK_LEN).ok_or("PRG-ROM size overflow")?;
        let chr_size = rom_size(header[5], chr_msb, CHR_BANK_LEN).ok_or("CHR-ROM size overflow")?;
        let trainer_size = if header[6] & 4 != 0 { TRAINER_LEN } else { 0 };
        let prg_start = HEADER_LEN + trainer_size;
        let chr_start = prg_start
            .checked_add(prg_size)
            .ok_or("PRG-ROM end overflow")?;
        let declared_end = chr_start
            .checked_add(chr_size)
            .ok_or("CHR-ROM end overflow")?;
        let mut cartridge = Self {
            header,
            vector_words: [None; 3],
            version,
            mapper,
            submapper,
            profile: board(version, &header, mapper, submapper, prg_size, chr_size),
            mirroring: if header[6] & 8 != 0 {
                Mirroring::FourScreen
            } else if header[6] & 1 != 0 {
                Mirroring::Vertical
            } else {
                Mirroring::Horizontal
            },
            battery: header[6] & 2 != 0,
            console: header[7] & 3,
            timing: if nes2 {
                Some(header[12] & 3)
            } else {
                (!legacy_padding && header[9] & !1 == 0).then_some(header[9] & 1)
            },
            prg_ram: if nes2 {
                ram_size(header[10] & 15)
            } else {
                (!legacy_padding && header[8] != 0).then_some(u64::from(header[8]) * CHR_BANK_LEN)
            },
            prg_nvram: nes2.then(|| ram_size(header[10] >> 4)).flatten(),
            chr_ram: nes2.then(|| ram_size(header[11] & 15)).flatten(),
            chr_nvram: nes2.then(|| ram_size(header[11] >> 4)).flatten(),
            trainer: (trainer_size > 0).then(|| Span::new(HEADER_LEN, trainer_size, len)),
            prg: Span::new(prg_start, prg_size, len),
            chr: Span::new(chr_start, chr_size, len),
            trailing: (declared_end < len)
                .then(|| Span::new(declared_end, len - declared_end, len)),
            miscellaneous_roms: nes2.then_some(header[14] & 3),
            legacy_padding,
        };
        cartridge.read_vectors(source)?;
        Ok(cartridge)
    }

    fn read_vectors(&mut self, source: &mut dyn Source) -> Result<(), String> {
        if self.profile == MapperProfile::Unqualified {
            return Ok(());
        }
        for index in 0..3 {
            let at = VECTORS_AT + index as u16 * 2;
            // The vectors lie in the fixed bank of every qualified board.
            let backed = self
                .cpu(Banks::default(), at)
                .file
                .filter(|offset| offset + 2 <= source.len());
            let Some(offset) = backed else {
                break;
            };
            let mut word = [0; 2];
            source.read(offset, &mut word)?;
            self.vector_words[index] = Some(u16::from_le_bytes(word));
        }
        Ok(())
    }

    /// One entry per complete word, including a truncated vector area.
    pub fn vectors(&self, banks: Banks) -> [Option<Vector>; 3] {
        std::array::from_fn(|index| {
            let address = self.vector_words[index]?;
            Some(Vector {
                name: VECTOR_NAMES[index],
                source: self.cpu(banks, VECTORS_AT + index as u16 * 2).file?,
                address,
                target: self.cpu(banks, address),
            })
        })
    }

    pub const fn console_label(&self) -> &'static str {
        match self.console {
            0 => "NES/Famicom",
            1 => "Vs. System (variant not mapped)",
            2 => "PlayChoice-10 (variant not mapped)",
            _ => "extended console type (variant not mapped)",
        }
    }

    pub const fn timing_label(&self) -> &'static str {
        match self.timing {
            Some(0) => "NTSC",
            Some(1) => "PAL",
            Some(2) => "multiple-region",
            Some(3) => "Dendy",
            _ => "unspecified",
        }
    }

    pub const fn section(&self, domain: Domain) -> Span {
        match domain {
            Domain::Prg => self.prg,
            Domain::Chr => self.chr,
        }
    }

    pub const fn bank_count(&self, domain: Domain) -> u64 {
        self.section(domain).declared / domain.unit()
    }

    /// The kind of bank that this board switches.
    pub fn switchable(&self) -> Option<Domain> {
        match self.profile {
            MapperProfile::Uxrom => Some(Domain::Prg),
            MapperProfile::Cnrom if self.bank_count(Domain::Chr) > 1 => Some(Domain::Chr),
            _ => None,
        }
    }

    /// The banks to choose from: those with bytes in the document. They come
    /// first, since only the end of a section can be missing.
    pub fn selectable(&self, domain: Domain) -> u64 {
        if self.switchable() == Some(domain) {
            self.section(domain).available.div_ceil(domain.unit())
        } else {
            0
        }
    }

    /// Map a CPU address only when the board and the selected bank give one
    /// physical byte. RAM, I/O and missing bytes stay explicit.
    pub fn cpu(&self, banks: Banks, address: u16) -> Mapping {
        let unresolved = |status| Mapping {
            domain: Domain::Prg,
            address,
            bank: None,
            file: None,
            status,
        };
        match address {
            0..0x2000 => return unresolved(MappingStatus::Ram),
            0x2000..0x6000 => return unresolved(MappingStatus::Io),
            0x6000..0x8000 => {
                let ram = self.prg_ram.is_some() || self.prg_nvram.is_some();
                return unresolved(if ram {
                    MappingStatus::Ram
                } else {
                    MappingStatus::Unresolved
                });
            }
            0x8000.. => {}
        }
        let upper = address >= 0xC000;
        let count = self.bank_count(Domain::Prg);
        let (bank, status) = match self.profile {
            MapperProfile::Nrom | MapperProfile::Cnrom => {
                (Some(u64::from(upper && count == 2)), MappingStatus::Fixed)
            }
            MapperProfile::Uxrom if upper => (count.checked_sub(1), MappingStatus::Fixed),
            MapperProfile::Uxrom => (banks.prg, MappingStatus::Selected),
            MapperProfile::Unqualified => return unresolved(MappingStatus::Unqualified),
        };
        let Some(bank) = bank else {
            return unresolved(MappingStatus::Unresolved);
        };
        let offset = u64::from(address) & (PRG_BANK_LEN - 1);
        self.map_bank(Domain::Prg, address, bank, offset, status)
    }

    /// PPU $0000-$1FFF is CHR; nametable and palette RAM are not ROM bytes.
    pub fn ppu(&self, banks: Banks, address: u16) -> Mapping {
        let unresolved = |status| Mapping {
            domain: Domain::Chr,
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
            return unresolved(if self.chr_ram.is_some() || self.chr_nvram.is_some() {
                MappingStatus::Ram
            } else if self.version == Version::INes {
                MappingStatus::Unresolved
            } else {
                MappingStatus::Missing
            });
        }
        let (bank, status) = match self.profile {
            MapperProfile::Nrom | MapperProfile::Uxrom => (Some(0), MappingStatus::Fixed),
            MapperProfile::Cnrom if self.bank_count(Domain::Chr) == 1 => {
                (Some(0), MappingStatus::Fixed)
            }
            MapperProfile::Cnrom => (banks.chr, MappingStatus::Selected),
            MapperProfile::Unqualified => return unresolved(MappingStatus::Unqualified),
        };
        let Some(bank) = bank else {
            return unresolved(MappingStatus::Unresolved);
        };
        self.map_bank(Domain::Chr, address, bank, u64::from(address), status)
    }

    fn map_bank(
        &self,
        domain: Domain,
        address: u16,
        bank: u64,
        offset: u64,
        status: MappingStatus,
    ) -> Mapping {
        let section = self.section(domain);
        let file = bank
            .checked_mul(domain.unit())
            .and_then(|start| start.checked_add(offset))
            .filter(|offset| *offset < section.available)
            .and_then(|offset| section.start.checked_add(offset));
        Mapping {
            domain,
            address,
            bank: Some(bank),
            file,
            status: if file.is_some() {
                status
            } else {
                MappingStatus::Missing
            },
        }
    }

    /// The bytes of a complete physical bank.
    pub fn bank_range(&self, domain: Domain, bank: u64) -> Option<Range> {
        let unit = domain.unit();
        self.section(domain)
            .part(bank, unit)
            .filter(|part| part.available == unit)
            .and_then(Span::range)
    }
}

impl Image {
    pub fn read(source: &mut dyn Source) -> Result<Self, String> {
        let cartridge = Cartridge::parse(source)?;
        Ok(Self {
            notes: notes(&cartridge),
            structures: structures(&cartridge),
            cartridge,
        })
    }
}

fn notes(cartridge: &Cartridge) -> Vec<String> {
    let header = &cartridge.header;
    let mut notes = Vec::new();
    for domain in [Domain::Prg, Domain::Chr] {
        let count = cartridge.bank_count(domain);
        if count > MAX_BANK_RECORDS {
            notes.push(format!(
                "{}: {count} banks declared; only the first {MAX_BANK_RECORDS} have individual records",
                domain.label()
            ));
        }
    }
    let mut note = |applies: bool, text: &str| {
        if applies {
            notes.push(text.to_owned());
        }
    };
    note(
        cartridge.prg.declared == 0,
        "No PRG-ROM declared. CPU vectors are unavailable",
    );
    if cartridge.version == Version::Nes2 {
        note(
            (cartridge.prg_nvram.is_some() || cartridge.chr_nvram.is_some()) && !cartridge.battery,
            "NES 2.0 declares NVRAM with the battery flag clear",
        );
        let console_mask = match cartridge.console {
            1 => 0xff,
            3 => 0x0f,
            _ => 0,
        };
        note(
            header[12] & !3 != 0
                || header[13] & !console_mask != 0
                || header[14] & !3 != 0
                || header[15] & 0x80 != 0,
            "Reserved NES 2.0 header bits are set. Unknown extensions are preserved",
        );
    } else if &header[7..] == b"DiskDude!" {
        note(
            true,
            "DiskDude! signature overlaps iNES mapper and RAM fields",
        );
    } else {
        note(
            header[9] & !1 != 0 || header[10] != 0,
            "Nonstandard iNES timing or extension bytes are preserved",
        );
    }
    note(
        cartridge.legacy_padding,
        "Nonzero legacy padding: upper mapper bits are not trusted",
    );
    note(
        cartridge.version == Version::INes && header[7] & 0x0C != 0,
        "Nonstandard iNES version bits; header interpretation is qualified",
    );
    note(
        !cartridge.prg.complete()
            || !cartridge.chr.complete()
            || cartridge.trainer.is_some_and(|span| !span.complete()),
        "Declared cartridge section is truncated; raw bytes remain accessible",
    );
    note(
        cartridge.chr.declared == 0
            && cartridge.version == Version::Nes2
            && cartridge.chr_ram.is_none()
            && cartridge.chr_nvram.is_none(),
        "NES 2.0 declares no CHR-ROM and no CHR-RAM; no CHR backing is inferred",
    );
    let qualified = cartridge.profile != MapperProfile::Unqualified;
    note(
        !qualified,
        "Mapper/submapper or bank layout is unqualified; CPU/PPU targets remain unresolved",
    );
    note(
        cartridge.miscellaneous_roms.is_some_and(|count| count > 0) && cartridge.trailing.is_none(),
        "Miscellaneous ROM count is declared but no trailing bytes are available",
    );
    note(
        qualified && cartridge.vector_words.contains(&None),
        "NMI/reset/IRQ vectors are not fully backed by PRG-ROM",
    );
    notes
}

fn structures(cartridge: &Cartridge) -> Vec<Structure> {
    let mut rows = Vec::new();
    let mut add = |name: String, record: (u64, u64), target, vector| {
        rows.push(Structure {
            name,
            record: Range {
                offset: record.0,
                len: record.1,
            },
            target,
            vector,
        });
    };
    let header = Range {
        offset: 0,
        len: HEADER_LEN,
    };
    let version = cartridge.version;
    add(
        format!("{} header", version.label()),
        (0, HEADER_LEN),
        Some(header),
        None,
    );
    if let Some(trainer) = cartridge.trainer {
        add("Trainer".into(), (6, 1), trainer.range(), None);
    }
    add("PRG-ROM".into(), (4, 1), cartridge.prg.range(), None);
    if cartridge.chr.declared > 0 {
        add("CHR-ROM".into(), (5, 1), cartridge.chr.range(), None);
    }
    for (domain, field) in [(Domain::Prg, 4), (Domain::Chr, 5)] {
        for bank in 0..cartridge.bank_count(domain).min(MAX_BANK_RECORDS) {
            add(
                format!("{} bank {bank}", domain.label()),
                (field, 1),
                cartridge.bank_range(domain, bank),
                None,
            );
        }
    }
    if let Some(trailing) = cartridge.trailing {
        let name = if cartridge.miscellaneous_roms.unwrap_or(0) > 0 {
            "Miscellaneous ROM (unsplit)"
        } else {
            "Unexplained trailing bytes"
        };
        let field = if version == Version::Nes2 { 14 } else { 15 };
        add(name.into(), (field, 1), trailing.range(), None);
    }
    // A vector lies in the fixed bank, so its source needs no selection.
    for (index, vector) in cartridge.vectors(Banks::default()).into_iter().enumerate() {
        if let Some(vector) = vector {
            add(
                format!("{} vector", vector.name),
                (vector.source, 2),
                None,
                Some(index),
            );
        }
    }
    rows
}

impl Structure {
    /// Where Enter goes with the banks that the user selected.
    pub fn target(&self, cartridge: &Cartridge, banks: Banks) -> Option<Range> {
        match self.vector {
            Some(index) => cartridge.vectors(banks)[index]
                .and_then(|vector| vector.target.file)
                .map(|offset| Range { offset, len: 1 }),
            None => self.target,
        }
    }
}
