//! The cartridge header and the two addresses that a file can have, from the
//! chapters "GBA Cartridge Header" and "GBA Memory Map" of GBATEK.

use crate::Source;

/// The fields end here, and the code of most cartridges starts here.
pub const HEADER_END: usize = 0xc0;
/// The most bytes that the cartridge bus shows.
pub const MAX_ROM: u64 = 32 * 1024 * 1024;
/// The size of the work RAM that receives a multiboot image.
pub const MAX_MULTIBOOT: u64 = 256 * 1024;
/// The value that every header has at 0B2h.
pub const FIXED: u8 = 0x96;

/// Where the console sees the first byte of the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Load {
    Cartridge,
    /// The console receives the image through the link cable.
    Multiboot,
}

impl Load {
    pub const ALL: [Self; 2] = [Self::Cartridge, Self::Multiboot];

    pub const fn base(self) -> u32 {
        match self {
            Self::Cartridge => 0x0800_0000,
            Self::Multiboot => 0x0200_0000,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Cartridge => "Cartridge",
            Self::Multiboot => "Multiboot",
        }
    }
}

pub struct Header {
    bytes: [u8; HEADER_END],
    /// The length of the file.
    pub len: u64,
}

impl Header {
    pub fn read(source: &mut dyn Source) -> Result<Self, String> {
        let len = source.len();
        let mut bytes = [0; HEADER_END];
        if len < HEADER_END as u64 {
            return Err("The file ends before the end of the cartridge header".into());
        }
        source.read(0, &mut bytes)?;
        Ok(Self { bytes, len })
    }

    /// The bytes of a header field.
    pub fn field(&self, start: usize, len: usize) -> &[u8] {
        self.bytes.get(start..start + len).unwrap_or_default()
    }

    pub fn byte(&self, at: usize) -> u8 {
        self.bytes.get(at).copied().unwrap_or_default()
    }

    /// The checksum that the bytes at 0A0h to 0BCh have.
    pub fn sum(&self) -> u8 {
        self.field(0xa0, 0x1d)
            .iter()
            .fold(0_u8, |sum, byte| sum.wrapping_sub(*byte))
            .wrapping_sub(0x19)
    }

    /// Whether the file fits the memory of a multiboot image.
    pub const fn can_multiboot(&self) -> bool {
        self.len <= MAX_MULTIBOOT
    }

    /// The offset of the instruction that the console executes first. It
    /// starts an image from another console behind the header.
    pub const fn entry(&self, load: Load) -> u32 {
        match load {
            Load::Multiboot if self.len > HEADER_END as u64 => HEADER_END as u32,
            _ => 0,
        }
    }

    /// What the user selected in the list of the load addresses.
    pub fn load(&self, selected: Option<u64>) -> Load {
        if selected == Some(1) && self.can_multiboot() {
            Load::Multiboot
        } else {
            Load::Cartridge
        }
    }
}
