//! ESP application images, as the chapter "Firmware Image Format" of the esptool
//! documentation describes them, and the files that hold several images.

use crate::Source;

/// The first byte of every image.
const MAGIC: u8 = 0xe9;
/// The header of the ESP8266. The later chips have 16 more bytes in it.
const SHORT_HEADER: usize = 8;
const LONG_HEADER: usize = 24;
const SEGMENT_HEADER: u64 = 8;
/// The boot loader of ESP-IDF accepts no more segments, and only segments of whole
/// words below this length.
pub const MAX_SEGMENTS: u8 = 16;
const MAX_SEGMENT: u32 = 16 * 1024 * 1024;
/// The flash modes of the header, QIO to slow read.
const FLASH_MODES: u8 = 6;
/// The bytes of a SHA-256 digest behind the checksum.
const DIGEST: u64 = 32;

/// A copy of the flash memory can have a boot loader and several programs. Besides
/// the start, boot loaders and the program of the ESP8266 are in one of these
/// sectors, and the programs of the other chips at a multiple of 64 KiB.
const SECTORS: [u64; 2] = [0x1000, 0x2000];
const PROGRAM_STEP: u64 = 0x1_0000;
/// The largest flash memory that a header can name.
const MAX_FLASH: u64 = 128 * 1024 * 1024;
pub const MAX_IMAGES: usize = 16;
/// The most headers whose segments a call reads. A hostile file has one at every
/// place, and a call has fuel for a limited number of reads.
const MAX_HEADERS: usize = 64;

/// The most bytes whose checksum a screen makes. The fuel of a call is enough for
/// them in the largest copy of a flash memory.
const MAX_CHECKED: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Chip {
    /// Its header has no field for the chip.
    Esp8266,
    /// The number of a later chip.
    Id(u16),
}

impl Chip {
    pub const fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Esp8266 => "ESP8266",
            Self::Id(0) => "ESP32",
            Self::Id(2) => "ESP32-S2",
            Self::Id(5) => "ESP32-C3",
            Self::Id(9) => "ESP32-S3",
            Self::Id(12) => "ESP32-C2",
            Self::Id(13) => "ESP32-C6",
            Self::Id(16) => "ESP32-H2",
            Self::Id(18) => "ESP32-P4",
            Self::Id(20) => "ESP32-C61",
            Self::Id(23) => "ESP32-C5",
            Self::Id(25) => "ESP32-H21",
            Self::Id(28) => "ESP32-H4",
            Self::Id(31) => "ESP32-E22",
            Self::Id(32) => "ESP32-S31",
            Self::Id(_) => return None,
        })
    }

    /// Whether the chip runs code at addresses with this high byte.
    const fn runs_code_at(self, high: u32) -> bool {
        match self {
            Self::Id(18) => high == 0x4f,
            Self::Id(31) => matches!(high, 0x30 | 0x31),
            Self::Id(32) => high == 0x2f,
            _ => high == 0x40,
        }
    }

    /// The `cpu=` line of the chip. The other chips have RISC-V processors.
    pub const fn profile(self) -> Option<&'static str> {
        Some(match self {
            Self::Esp8266 => "esp8266",
            Self::Id(0) => "esp32",
            Self::Id(2) => "esp32s2",
            Self::Id(9) => "esp32s3",
            Self::Id(_) => return None,
        })
    }

    /// The memory of the chip at an address, with the letters of its use. `None`
    /// for a chip whose memory the plugin does not know.
    pub fn memory(self, address: u32) -> Option<Memory> {
        /// The first and the last address of each part, its name and its use.
        type Parts = &'static [(u32, u32, &'static str, &'static str)];
        const ESP8266: Parts = &[
            (0x3ffe_8000, 0x3fff_ffff, "DRAM", "rw"),
            (0x4010_0000, 0x4010_ffff, "IRAM", "rwx"),
            (0x4020_0000, 0x402f_ffff, "IROM", "rx"),
        ];
        const ESP32: Parts = &[
            (0x3f40_0000, 0x3f7f_ffff, "DROM", "r"),
            (0x3f80_0000, 0x3fbf_ffff, "PSRAM", "rw"),
            (0x3ff8_0000, 0x3ff8_1fff, "RTC fast", "rw"),
            (0x3ffa_e000, 0x3fff_ffff, "DRAM", "rw"),
            (0x4007_0000, 0x400b_ffff, "IRAM", "rwx"),
            (0x400c_0000, 0x400c_1fff, "RTC fast", "rwx"),
            (0x400d_0000, 0x403f_ffff, "IROM", "rx"),
            (0x5000_0000, 0x5000_1fff, "RTC slow", "rwx"),
        ];
        const ESP32S2: Parts = &[
            (0x3f00_0000, 0x3f3f_ffff, "DROM", "r"),
            (0x3f50_0000, 0x3ff7_ffff, "PSRAM", "rw"),
            (0x3ff9_e000, 0x3ff9_ffff, "RTC fast", "rw"),
            (0x3ffb_0000, 0x3fff_ffff, "DRAM", "rw"),
            (0x4002_0000, 0x4006_ffff, "IRAM", "rwx"),
            (0x4007_0000, 0x4007_1fff, "RTC fast", "rwx"),
            (0x4008_0000, 0x407f_ffff, "IROM", "rx"),
            (0x5000_0000, 0x5000_1fff, "RTC slow", "rwx"),
        ];
        const ESP32S3: Parts = &[
            (0x3c00_0000, 0x3dff_ffff, "DROM", "r"),
            (0x3fc8_8000, 0x3fcf_ffff, "DRAM", "rw"),
            (0x4037_0000, 0x403d_ffff, "IRAM", "rwx"),
            (0x4200_0000, 0x43ff_ffff, "IROM", "rx"),
            (0x5000_0000, 0x5000_1fff, "RTC slow", "rwx"),
            (0x600f_e000, 0x600f_ffff, "RTC fast", "rwx"),
        ];
        let parts = match self {
            Self::Esp8266 => ESP8266,
            Self::Id(0) => ESP32,
            Self::Id(2) => ESP32S2,
            Self::Id(9) => ESP32S3,
            Self::Id(_) => return None,
        };
        parts
            .iter()
            .find(|(first, last, ..)| (*first..=*last).contains(&address))
            .map(|(_, _, name, access)| Memory { name, access })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Memory {
    pub name: &'static str,
    /// `r`, `w` and `x`, as the address map writes them.
    pub access: &'static str,
}

/// What the addresses of a segment are good for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    Mapped,
    /// A segment at the address 0 fills the file up to the next one.
    Padding,
    /// It has no bytes.
    Empty,
    /// Another segment in front of it has some of its addresses.
    Taken,
    /// Its addresses need more than 32 bits.
    Outside,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Segment {
    /// The file offset of its header, which is in front of its bytes.
    pub header: u64,
    pub start: u64,
    pub address: u32,
    pub length: u32,
    /// The bytes that the file has. A file can end inside a segment.
    pub present: u64,
    pub place: Place,
}

impl Segment {
    /// The last address, for a segment with bytes.
    pub fn last(&self) -> u64 {
        u64::from(self.address) + u64::from(self.length.max(1)) - 1
    }
}

pub struct Image {
    /// The file offset of its first byte.
    pub start: u64,
    header: Vec<u8>,
    pub chip: Chip,
    pub segments: Vec<Segment>,
    /// The file offset of the checksum, when the file has all segments.
    pub checksum: Option<u64>,
    /// The first file offset behind it.
    pub end: u64,
}

/// The result of the checksum of an image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Checksum {
    /// The value in the file and the one that the bytes give.
    Sum { found: u8, expected: u8 },
    /// The file ends in front of it.
    Missing,
    /// The segments have more bytes than a screen can check.
    TooLarge,
}

fn word(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..)
        .and_then(|bytes| bytes.first_chunk())
        .map_or(0, |bytes| u32::from_le_bytes(*bytes))
}

/// Up to `length` bytes at `offset`, fewer at the end of the file.
fn bytes(source: &mut dyn Source, offset: u64, length: usize) -> Result<Vec<u8>, String> {
    let rest = source.len().saturating_sub(offset);
    let length = usize::try_from(rest).map_or(length, |rest| rest.min(length));
    let mut bytes = vec![0; length];
    if length > 0 {
        source.read(offset, &mut bytes)?;
    }
    Ok(bytes)
}

impl Image {
    /// The header at `start`, without the segments. `None` when no image starts
    /// there.
    fn header(source: &mut dyn Source, start: u64) -> Result<Option<Self>, String> {
        let mut header = bytes(source, start, LONG_HEADER)?;
        if header.len() < SHORT_HEADER || header[0] != MAGIC {
            return Ok(None);
        }
        // An image of the ESP8266 has the address of its first segment where the
        // later chips have the pins of the flash memory. The high byte of such an
        // address is no drive strength of a pin.
        let chip = if matches!(header.get(11), Some(0x3f | 0x40)) {
            header.truncate(SHORT_HEADER);
            Chip::Esp8266
        } else {
            let low = header.get(12).copied().unwrap_or_default();
            let high = header.get(13).copied().unwrap_or_default();
            Chip::Id(u16::from_le_bytes([low, high]))
        };
        Ok(Some(Self {
            start,
            chip,
            segments: Vec::new(),
            checksum: None,
            end: start + header.len() as u64,
            header,
        }))
    }

    fn read_segments(&mut self, source: &mut dyn Source) -> Result<(), String> {
        let length = source.len();
        for _ in 0..self.segment_count().min(MAX_SEGMENTS) {
            let header = bytes(source, self.end, SEGMENT_HEADER as usize)?;
            if header.len() < SEGMENT_HEADER as usize {
                return Ok(());
            }
            let start = self.end + SEGMENT_HEADER;
            let mut segment = Segment {
                header: self.end,
                start,
                address: word(&header, 0),
                length: word(&header, 4),
                present: 0,
                place: Place::Mapped,
            };
            segment.present = u64::from(segment.length).min(length - start);
            segment.place = self.place(&segment);
            self.end = start + segment.present;
            let cut = segment.present < segment.length.into();
            self.segments.push(segment);
            if cut {
                return Ok(());
            }
        }
        // The checksum is the last byte of a line of 16 bytes.
        let checksum = self.end | 15;
        if checksum < length {
            self.checksum = Some(checksum);
            let digest = if self.has_digest() { DIGEST } else { 0 };
            self.end = (checksum + 1 + digest).min(length);
        } else {
            self.end = length;
        }
        Ok(())
    }

    fn place(&self, segment: &Segment) -> Place {
        let (first, last) = (u64::from(segment.address), segment.last());
        if segment.length == 0 {
            Place::Empty
        } else if segment.address == 0 {
            Place::Padding
        } else if last > u32::MAX.into() {
            Place::Outside
        } else if self
            .mapped()
            .any(|other| first <= other.last() && u64::from(other.address) <= last)
        {
            Place::Taken
        } else {
            Place::Mapped
        }
    }

    /// The segments with addresses.
    pub fn mapped(&self) -> impl Iterator<Item = &Segment> {
        self.segments
            .iter()
            .filter(|segment| segment.place == Place::Mapped)
    }

    /// Whether the fields have values that an image can have. The magic number
    /// alone is too weak for a place that no signature chose.
    fn is_plausible(&self) -> bool {
        self.has_possible_counts()
            && self.chip.runs_code_at(self.entry() >> 24)
            && self.chip.name().is_some()
    }

    /// Whether the fields that are the same for every chip have possible values.
    pub fn has_possible_counts(&self) -> bool {
        (1..=MAX_SEGMENTS).contains(&self.segment_count())
            && self.byte(2) < FLASH_MODES
            && self.byte(23) < 2
    }

    /// Whether the file has the whole image, and its segments are such as the
    /// boot loader accepts. What looks like a header inside it belongs to it.
    fn is_whole(&self) -> bool {
        self.is_plausible()
            && self.checksum.is_some()
            && self.segments.iter().all(|segment| {
                (self.chip == Chip::Esp8266 || segment.length % 4 == 0)
                    && segment.length < MAX_SEGMENT
            })
    }

    /// Whether a byte of the file has an address.
    fn has_addresses(&self) -> bool {
        self.mapped().any(|segment| segment.present > 0)
    }

    /// Another image starts at `place`. A damaged length or an update that
    /// stopped can claim its bytes.
    fn stop_at(&mut self, place: u64) {
        if self.end <= place {
            return;
        }
        self.end = place;
        self.checksum = self.checksum.filter(|checksum| *checksum < place);
        self.segments.retain(|segment| segment.start <= place);
        for segment in &mut self.segments {
            segment.present = segment.present.min(place - segment.start);
        }
    }

    /// A field of the header, 0 behind its end.
    pub fn byte(&self, at: usize) -> u8 {
        self.header.get(at).copied().unwrap_or_default()
    }

    /// The bytes of a field.
    pub fn field(&self, at: usize, length: usize) -> &[u8] {
        self.header.get(at..at + length).unwrap_or_default()
    }

    pub fn header_length(&self) -> u64 {
        self.header.len() as u64
    }

    pub fn segment_count(&self) -> u8 {
        self.byte(1)
    }

    pub fn entry(&self) -> u32 {
        word(&self.header, 4)
    }

    /// The file offset of the entry point.
    pub fn entry_offset(&self) -> Option<u64> {
        let entry = u64::from(self.entry());
        self.mapped()
            .filter_map(|segment| {
                let distance = entry.checked_sub(segment.address.into())?;
                (distance < segment.present).then_some(segment.start + distance)
            })
            .next()
    }

    /// Whether a SHA-256 digest of the image is behind the checksum.
    pub fn has_digest(&self) -> bool {
        self.byte(23) == 1
    }

    /// Whether the file has all bytes of the digest.
    pub fn digest_is_whole(&self) -> bool {
        self.checksum
            .is_some_and(|checksum| self.end - checksum > DIGEST)
    }

    /// Compare the checksum with the bytes of the segments.
    pub fn check(&self, source: &mut dyn Source) -> Result<Checksum, String> {
        const SEED: u8 = 0xef;
        const PART: usize = 64 * 1024;
        let Some(at) = self.checksum else {
            return Ok(Checksum::Missing);
        };
        let total: u64 = self.segments.iter().map(|segment| segment.present).sum();
        if total > MAX_CHECKED {
            return Ok(Checksum::TooLarge);
        }
        let mut expected = SEED;
        let mut buffer = vec![0; PART];
        for segment in &self.segments {
            let mut done = 0;
            while done < segment.present {
                let length = (segment.present - done).min(PART as u64);
                let part = &mut buffer[..length as usize];
                source.read(segment.start + done, part)?;
                expected ^= exclusive_or(part);
                done += length;
            }
        }
        let mut found = [0];
        source.read(at, &mut found)?;
        Ok(Checksum::Sum {
            found: found[0],
            expected,
        })
    }
}

/// The exclusive or of the bytes. A screen has fuel for only a few instructions per
/// byte of a large image, so this takes eight bytes at once and few loops.
fn exclusive_or(bytes: &[u8]) -> u8 {
    let (words, rest) = bytes.as_chunks::<8>();
    let (blocks, words) = words.as_chunks::<8>();
    let mut sum = 0;
    for [a, b, c, d, e, f, g, h] in blocks {
        sum ^= u64::from_ne_bytes(*a) ^ u64::from_ne_bytes(*b);
        sum ^= u64::from_ne_bytes(*c) ^ u64::from_ne_bytes(*d);
        sum ^= u64::from_ne_bytes(*e) ^ u64::from_ne_bytes(*f);
        sum ^= u64::from_ne_bytes(*g) ^ u64::from_ne_bytes(*h);
    }
    for word in words {
        sum ^= u64::from_ne_bytes(*word);
    }
    sum.to_ne_bytes()
        .iter()
        .chain(rest)
        .fold(0, |sum, byte| sum ^ byte)
}

/// The images of a file, in order.
pub struct Images(pub Vec<Image>);

impl Images {
    /// Find the images. A file without one gives the reason.
    pub fn read(source: &mut dyn Source) -> Result<Self, String> {
        let mut images: Vec<Image> = Vec::new();
        let mut headers = 0;
        let length = source.len();
        let places = [0]
            .into_iter()
            .chain(SECTORS)
            .chain((1..MAX_FLASH / PROGRAM_STEP).map(|step| step * PROGRAM_STEP))
            .take_while(|place| *place < length);
        for place in places {
            let inside = |image: &Image| image.is_whole() && place < image.end;
            if images.last().is_some_and(inside) {
                continue;
            }
            let Some(mut image) = Image::header(source, place)? else {
                continue;
            };
            // The start of the file needs only the magic number, so a damaged
            // header still shows its fields.
            if place > 0 && !image.is_plausible() {
                continue;
            }
            if headers == MAX_HEADERS {
                break;
            }
            headers += 1;
            image.read_segments(source)?;
            if let Some(last) = images.last_mut() {
                last.stop_at(place);
            }
            images.push(image);
        }
        // The map cannot show an image without addresses, such as the header that
        // is left of an erased program.
        if images.iter().any(Image::has_addresses) {
            images.retain(Image::has_addresses);
        }
        images.truncate(MAX_IMAGES);
        if images.is_empty() {
            return Err("The file has no ESP application image".into());
        }
        Ok(Self(images))
    }

    /// The number of the image that the user selected. Without a selection it is
    /// the second one of a file with several, because the first one is the boot
    /// loader.
    pub fn shown(&self, selected: Option<u64>) -> usize {
        selected
            .and_then(|selected| usize::try_from(selected).ok())
            .filter(|selected| *selected < self.0.len())
            .unwrap_or(usize::from(self.0.len() > 1))
    }
}
