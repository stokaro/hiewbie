//! The Flash address map of a raw image (ADR 0015, address-map point 2): the
//! file from the address 0, with the vectors of the ATmega328P.

use std::fmt::Write;

use crate::Source;
use crate::decode::FULL_FLASH;

/// The vectors of the ATmega328P, two words each from the address 0, with the
/// names that avr-libc gives them.
pub const VECTORS: [&str; 26] = [
    "RESET",
    "INT0",
    "INT1",
    "PCINT0",
    "PCINT1",
    "PCINT2",
    "WDT",
    "TIMER2_COMPA",
    "TIMER2_COMPB",
    "TIMER2_OVF",
    "TIMER1_CAPT",
    "TIMER1_COMPA",
    "TIMER1_COMPB",
    "TIMER1_OVF",
    "TIMER0_COMPA",
    "TIMER0_COMPB",
    "TIMER0_OVF",
    "SPI_STC",
    "USART_RX",
    "USART_UDRE",
    "USART_TX",
    "ADC",
    "EE_READY",
    "ANALOG_COMP",
    "TWI",
    "SPM_READY",
];

/// The bytes of one vector, a `jmp`.
pub const VECTOR_BYTES: u64 = 4;

/// What the bytes of the document are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Image {
    /// The bytes of the Flash.
    Raw,
    Elf,
    /// Records of text, which the plugin does not read.
    IntelHex,
}

pub fn image(source: &mut dyn Source) -> Result<Image, String> {
    let mut head = [0; 9];
    let len = source.len().min(head.len() as u64) as usize;
    let head = &mut head[..len];
    source.read(0, head)?;
    Ok(match head {
        [0x7f, b'E', b'L', b'F', ..] => Image::Elf,
        [b':', digits @ ..]
            if digits.len() == 8 && digits.iter().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            Image::IntelHex
        }
        _ => Image::Raw,
    })
}

/// Whether the file has the two bytes at the start of vector `index`.
pub const fn has_vector(len: u64, index: u64) -> bool {
    len >= VECTOR_BYTES * index + 2
}

/// The records of the map. Empty for a file that is not a raw image, which the
/// editor reports.
pub fn reply(source: &mut dyn Source) -> String {
    let len = source.len();
    if len == 0 || image(source) != Ok(Image::Raw) {
        return String::new();
    }
    let mut out = String::new();
    let _ = writeln!(out, "R 0 {} - 0 rx", len.min(FULL_FLASH) - 1);
    for (index, name) in (0..).zip(VECTORS) {
        if !has_vector(len, index) {
            break;
        }
        let entry = if index == 0 { " entry" } else { "" };
        let _ = writeln!(out, "E {} {name}{entry}", VECTOR_BYTES * index);
    }
    out
}
