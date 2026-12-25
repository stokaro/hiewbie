//! The cartridge header at 0100h to 014Fh and the banks of the ROM, from the
//! chapters "The Cartridge Header" and "MBCs" of Pan Docs.

use crate::Source;

pub const BANK: u64 = 16 * 1024;
/// The entry point. The boot ROM jumps there.
pub const ENTRY: u64 = 0x100;
/// The fields that this module reads end here.
pub const HEADER_END: usize = 0x150;
/// The largest ROM that a header can declare.
const MAX_ROM: u64 = 8 * 1024 * 1024;

/// The chip that switches the banks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mapper {
    /// 32 KiB without banks.
    None,
    Mbc1,
    Mbc2,
    Mbc3,
    Mbc5,
    /// A chip whose banks this plugin does not know.
    Other,
}

impl Mapper {
    /// How many banks the chip can address. MBC3 includes the MBC30.
    const fn limit(self) -> u64 {
        match self {
            Self::None => 2,
            Self::Mbc1 => 128,
            Self::Mbc2 => 16,
            Self::Mbc3 => 256,
            Self::Mbc5 => 512,
            Self::Other => 1,
        }
    }

    pub const fn switches(self) -> bool {
        matches!(self, Self::Mbc1 | Self::Mbc2 | Self::Mbc3 | Self::Mbc5)
    }

    /// The largest ROM, in banks, on which the chip can show bank 0 at 4000h.
    ///
    /// The first three chips read a bank number of 0 as 1. They compare all
    /// bits of the register, and a ROM uses only the bits that it needs. When
    /// it needs fewer than the register has, a value with only the highest bit
    /// passes the comparison and selects bank 0: 10h on an MBC1, 8 on an MBC2
    /// and 40h on an MBC3.
    const fn shows_zero(self) -> u64 {
        match self {
            Self::Mbc1 => 16,
            Self::Mbc2 => 8,
            Self::Mbc3 => 64,
            Self::Mbc5 => 512,
            Self::None | Self::Other => 0,
        }
    }
}

/// The name of a cartridge type byte and its mapper.
fn kind(byte: u8) -> (&'static str, Mapper) {
    match byte {
        0x00 => ("ROM only", Mapper::None),
        0x01 => ("MBC1", Mapper::Mbc1),
        0x02 => ("MBC1+RAM", Mapper::Mbc1),
        0x03 => ("MBC1+RAM+battery", Mapper::Mbc1),
        0x05 => ("MBC2", Mapper::Mbc2),
        0x06 => ("MBC2+battery", Mapper::Mbc2),
        0x08 => ("ROM+RAM", Mapper::None),
        0x09 => ("ROM+RAM+battery", Mapper::None),
        0x0b => ("MMM01", Mapper::Other),
        0x0c => ("MMM01+RAM", Mapper::Other),
        0x0d => ("MMM01+RAM+battery", Mapper::Other),
        0x0f => ("MBC3+timer+battery", Mapper::Mbc3),
        0x10 => ("MBC3+timer+RAM+battery", Mapper::Mbc3),
        0x11 => ("MBC3", Mapper::Mbc3),
        0x12 => ("MBC3+RAM", Mapper::Mbc3),
        0x13 => ("MBC3+RAM+battery", Mapper::Mbc3),
        0x19 => ("MBC5", Mapper::Mbc5),
        0x1a => ("MBC5+RAM", Mapper::Mbc5),
        0x1b => ("MBC5+RAM+battery", Mapper::Mbc5),
        0x1c => ("MBC5+rumble", Mapper::Mbc5),
        0x1d => ("MBC5+rumble+RAM", Mapper::Mbc5),
        0x1e => ("MBC5+rumble+RAM+battery", Mapper::Mbc5),
        0x20 => ("MBC6", Mapper::Other),
        0x22 => ("MBC7+sensor+rumble+RAM+battery", Mapper::Other),
        0xfc => ("Pocket Camera", Mapper::Other),
        0xfd => ("Bandai TAMA5", Mapper::Other),
        0xfe => ("HuC3", Mapper::Other),
        0xff => ("HuC1+RAM+battery", Mapper::Other),
        _ => ("unknown", Mapper::Other),
    }
}

/// A range of the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub start: u64,
    pub len: u64,
}

pub struct Cartridge {
    bytes: [u8; HEADER_END],
    /// The length of the file. A ROM image has no other parts, so this and not
    /// the header says which banks there are.
    pub len: u64,
    pub kind: &'static str,
    pub mapper: Mapper,
}

impl Cartridge {
    pub fn read(source: &mut dyn Source) -> Result<Self, String> {
        let len = source.len();
        let mut bytes = [0; HEADER_END];
        if len < HEADER_END as u64 {
            return Err("The file ends before the end of the cartridge header".into());
        }
        source.read(0, &mut bytes)?;
        let (kind, mapper) = kind(bytes[0x147]);
        Ok(Self {
            bytes,
            len,
            kind,
            mapper,
        })
    }

    /// The bytes of a header field.
    pub fn field(&self, start: usize, len: usize) -> &[u8] {
        self.bytes.get(start..start + len).unwrap_or_default()
    }

    pub fn byte(&self, at: usize) -> u8 {
        self.bytes.get(at).copied().unwrap_or_default()
    }

    /// The Game Boy Color flag took the last byte of the title.
    pub fn title(&self) -> &[u8] {
        let long = self.byte(0x143) & 0x80 == 0;
        self.field(0x134, if long { 16 } else { 15 })
    }

    /// The size that the header declares.
    pub fn declared(&self) -> Option<u64> {
        let code = self.byte(0x148);
        (code <= 8).then(|| (2 * BANK) << code)
    }

    /// The banks that have bytes in the file and that the chip can address.
    pub fn banks(&self) -> u64 {
        self.len.div_ceil(BANK).min(self.mapper.limit())
    }

    /// Whether the chip can show the bank at 4000h. MBC1 looks only at the
    /// lower five bits when it reads 0 as 1, so that it also skips 20h, 40h and
    /// 60h.
    pub fn reaches(&self, bank: u64) -> bool {
        let skipped = match self.mapper {
            Mapper::Mbc1 => bank.is_multiple_of(32),
            _ => bank == 0,
        };
        self.mapper.switches() && (!skipped || self.banks() <= self.mapper.shows_zero())
    }

    pub fn bank(&self, bank: u64) -> Option<Span> {
        if bank >= self.banks() {
            return None;
        }
        let start = bank * BANK;
        Some(Span {
            start,
            len: BANK.min(self.len - start),
        })
    }

    /// The bytes behind the last bank.
    pub fn rest(&self) -> Option<Span> {
        let start = self.banks() * BANK;
        let len = self.len.checked_sub(start).filter(|len| *len > 0)?;
        Some(Span { start, len })
    }

    /// The bank at 4000h: the second one without a mapper, or the selected one
    /// that the chip can show there.
    pub fn window(&self, selected: Option<u64>) -> Option<Span> {
        if self.mapper == Mapper::None {
            return self.bank(1);
        }
        self.bank(selected.filter(|bank| self.reaches(*bank))?)
    }

    /// The header checksum that the bytes at 0134h to 014Ch have.
    pub fn header_sum(&self) -> u8 {
        self.field(0x134, 0x19)
            .iter()
            .fold(0, |sum: u8, byte| sum.wrapping_sub(*byte).wrapping_sub(1))
    }

    pub fn declared_header_sum(&self) -> u8 {
        self.byte(0x14d)
    }

    pub fn declared_global_sum(&self) -> u16 {
        u16::from_be_bytes([self.byte(0x14e), self.byte(0x14f)])
    }

    /// The sum of all bytes but the two of the global checksum. `None` for a
    /// file that is larger than any cartridge.
    pub fn global_sum(&self, source: &mut dyn Source) -> Result<Option<u16>, String> {
        if self.len > MAX_ROM {
            return Ok(None);
        }
        let mut buffer = vec![0; BANK as usize];
        let mut sum = 0_u16;
        let mut at = 0;
        while at < self.len {
            let part = &mut buffer[..BANK.min(self.len - at) as usize];
            source.read(at, part)?;
            sum = sum.wrapping_add(total(part));
            at += part.len() as u64;
        }
        let [high, low] = self.declared_global_sum().to_be_bytes();
        Ok(Some(sum.wrapping_sub(high.into()).wrapping_sub(low.into())))
    }
}

/// The sum of the bytes. It adds eight at once, because a screen has fuel for
/// only a few instructions per byte of the largest cartridge.
fn total(bytes: &[u8]) -> u16 {
    const LOW: u64 = 0x00ff_00ff_00ff_00ff;
    // Each step adds up to 510 to a lane of 16 bits.
    const STEPS: usize = 128;
    let mut sum = 0_u16;
    for block in bytes.chunks(8 * STEPS) {
        let (words, rest) = block.as_chunks::<8>();
        let mut lanes = 0_u64;
        for word in words {
            let word = u64::from_le_bytes(*word);
            lanes += (word & LOW) + (word >> 8 & LOW);
        }
        for lane in 0..4 {
            sum = sum.wrapping_add((lanes >> (16 * lane)) as u16);
        }
        for byte in rest {
            sum = sum.wrapping_add((*byte).into());
        }
    }
    sum
}
