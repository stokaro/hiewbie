//! Text mappings for ASCII-compatible DOS code pages. C0 bytes remain controls.

const CP437: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ',
    'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ',
    'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕',
    '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐',
    '▀', 'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩', '≡', '±',
    '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{a0}',
];

// Upper half of the standard IBM 866 mapping.
const CP866: [char; 128] = [
    'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С', 'Т',
    'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я', 'а', 'б', 'в', 'г', 'д', 'е',
    'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п', '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕',
    '╣', '║', '╗', '╝', '╜', '╛', '┐', '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '╧', '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐',
    '▀', 'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я', 'Ё', 'ё',
    'Є', 'є', 'Ї', 'ї', 'Ў', 'ў', '°', '∙', '·', '√', '№', '¤', '■', '\u{a0}',
];

/// Decode one IBM 437 byte using the standard text mapping.
#[must_use]
pub fn cp437(byte: u8) -> char {
    if byte.is_ascii() {
        char::from(byte)
    } else {
        CP437[usize::from(byte - 0x80)]
    }
}

/// Encode a character using the exact IBM 437 text mapping.
#[must_use]
pub fn encode_cp437(character: char) -> Option<u8> {
    if character.is_ascii() {
        Some(character as u8)
    } else {
        CP437
            .iter()
            .position(|&mapped| mapped == character)
            .map(|index| 0x80 + index as u8)
    }
}

/// Decode one IBM 866 byte using the standard text mapping.
#[must_use]
pub fn cp866(byte: u8) -> char {
    if byte.is_ascii() {
        char::from(byte)
    } else {
        CP866[usize::from(byte - 0x80)]
    }
}

/// HIEW's character search compares representable case pairs in CP437.
#[must_use]
pub fn cp437_case_map() -> [u8; 256] {
    oem_case_map(cp437)
}

/// The CP866 character field also compares Cyrillic case pairs.
#[must_use]
pub fn cp866_case_map() -> [u8; 256] {
    oem_case_map(cp866)
}

fn oem_case_map(decode: fn(u8) -> char) -> [u8; 256] {
    std::array::from_fn(|index| {
        let byte = index as u8;
        if byte.is_ascii() {
            return byte.to_ascii_lowercase();
        }
        let character = decode(byte);
        let mut lower = character.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(mapped), None) if mapped != character => (0..=u8::MAX)
                .find(|&candidate| decode(candidate) == mapped)
                .unwrap_or(byte),
            _ => byte,
        }
    })
}

/// Display an OEM byte as a PC console cell, including the IBM C0 graphics.
#[must_use]
pub fn pc_glyph(byte: u8) -> char {
    const C0: [char; 32] = [
        ' ', '☺', '☻', '♥', '♦', '♣', '♠', '•', '◘', '○', '◙', '♂', '♀', '♪', '♫', '☼', '►', '◄',
        '↕', '‼', '¶', '§', '▬', '↨', '↑', '↓', '→', '←', '∟', '↔', '▲', '▼',
    ];
    match byte {
        0..=0x1f => C0[usize::from(byte)],
        0x7f => '⌂',
        _ => cp437(byte),
    }
}

/// The byte that [`pc_glyph`] draws as this character. A blank is a space.
#[must_use]
pub fn encode_pc_glyph(character: char) -> Option<u8> {
    encode_cp437(character).or_else(|| {
        (0..0x20)
            .chain([0x7f])
            .find(|&byte| pc_glyph(byte) == character)
    })
}

mod legacy;

pub use legacy::LegacyCodePage;

/// Single-byte console glyphs for legacy encoded output.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ConsoleCodePage {
    #[default]
    Cp437,
    Cp866,
    /// A native SBCS codec used after the conversion or translation table.
    Native(crate::encoding::EncodingId),
}

impl ConsoleCodePage {
    pub(crate) fn glyph(self, byte: u8) -> char {
        use crate::encoding::{self, DecodeStatus};

        match self {
            Self::Cp866 if byte >= 0x80 => cp866(byte),
            Self::Native(id) => encoding::decode_first(id, &[byte], 0)
                .filter(|unit| unit.status == DecodeStatus::Valid)
                .and_then(|unit| unit.text.chars().next())
                .map_or('�', |character| {
                    if character.is_ascii_control() {
                        pc_glyph(character as u8)
                    } else if encoding::is_display_control(character) {
                        '�'
                    } else {
                        character
                    }
                }),
            _ => pc_glyph(byte),
        }
    }
}
