//! HIEW 8.63 binary Names record stream inside a version-1 BriefLZ envelope.

use super::{
    Address, ImportedNames, Records, TransferError, add_record, check_input_size, check_line,
    failure,
};
use crate::{
    annotations::{MAX_ANNOTATION_TEXT, MAX_ANNOTATIONS},
    codepage::{cp437, encode_cp437},
};

const HEADER: &[u8; 20] = b"HiewNames\0\0\0\0\0\x07PBLZ\x01";
const HEADER_SIZE: usize = HEADER.len() + 3 * size_of::<u32>();
const RECORD_HEADER_SIZE: usize = size_of::<u64>() + 1;
const MAX_DECODED_BYTES: usize = MAX_ANNOTATIONS * (RECORD_HEADER_SIZE + MAX_ANNOTATION_TEXT + 1);
const MATCH_LENGTH_BIAS: usize = 2;
const TAG_BITS: usize = u16::BITS as usize;

pub(super) fn parse(input: &[u8]) -> Result<ImportedNames, TransferError> {
    check_input_size(input)?;
    let (header, packed) = input
        .split_first_chunk::<HEADER_SIZE>()
        .ok_or_else(|| failure(0, "Truncated HIEW binary Names header"))?;
    if !header.starts_with(HEADER) {
        return Err(failure(
            0,
            "Unsupported HIEW binary Names signature or version",
        ));
    }
    let original_length = header_word(header, 20) as usize;
    let packed_length = header_word(header, 24) as usize;
    if !(1..=MAX_DECODED_BYTES).contains(&original_length) {
        return Err(failure(
            0,
            "Decoded HIEW binary Names size is out of bounds",
        ));
    }
    if packed_length != packed.len() {
        return Err(failure(
            0,
            "HIEW binary Names packed size does not match the file",
        ));
    }
    let decoded = unpack(packed, original_length)
        .ok_or_else(|| failure(0, "Invalid BriefLZ data in HIEW binary Names"))?;
    if decoded.last() != Some(&0) {
        return Err(failure(
            0,
            "HIEW binary Names is missing its final record terminator",
        ));
    }
    if checksum(&decoded) != header_word(header, 28) {
        return Err(failure(0, "HIEW binary Names checksum does not match"));
    }

    let mut records = Records::new();
    let mut remaining = decoded.as_slice();
    let mut index = 0;
    while !remaining.is_empty() {
        index += 1;
        if index > MAX_ANNOTATIONS {
            return Err(failure(index, super::TOO_MANY));
        }
        let (prefix, text) = remaining
            .split_first_chunk::<RECORD_HEADER_SIZE>()
            .ok_or_else(|| failure(index, "Truncated HIEW binary Names record"))?;
        let terminator = text
            .iter()
            .position(|&byte| byte == 0)
            .ok_or_else(|| failure(index, "Missing HIEW binary Names record terminator"))?;
        remaining = &text[terminator + 1..];
        let text = &text[..terminator];
        let (address, comment) = split_anchor(prefix, index)?;
        check_line(text, index)?;
        let text: String = text.iter().copied().map(cp437).collect();
        add_record(&mut records, index, address, &text, comment, None)?;
    }
    ImportedNames::from_records(records, None, 0)
}

fn header_word(header: &[u8; HEADER_SIZE], offset: usize) -> u32 {
    u32::from_le_bytes(
        header[offset..offset + size_of::<u32>()]
            .try_into()
            .expect("fixed Names header field"),
    )
}

fn split_anchor(
    prefix: &[u8; RECORD_HEADER_SIZE],
    index: usize,
) -> Result<(Address, bool), TransferError> {
    let offset = u64::from_le_bytes(prefix[..8].try_into().expect("fixed Names address field"));
    match prefix[8] {
        0 => Ok((Address::File(offset), false)),
        1 => Ok((Address::Virtual(offset), false)),
        2 => Ok((Address::File(offset), true)),
        3 => Ok((Address::Virtual(offset), true)),
        _ => Err(failure(index, "Unsupported HIEW binary Names record flags")),
    }
}

pub(super) fn write(records: Records) -> Result<Vec<u8>, String> {
    let mut decoded = Vec::new();
    for ((address, comment), record) in records {
        let flags = match address {
            Address::File(_) => 0,
            Address::Virtual(_) => 1,
            _ => return Err("Unsupported address in HIEW binary Names output".into()),
        } | (u8::from(comment) << 1);
        decoded.extend_from_slice(&address.number().to_le_bytes());
        decoded.push(flags);
        for character in record.value.text().expect("text record").chars() {
            let byte = encode_cp437(character)
                .ok_or("Text cannot be represented in the CP437 HIEW Names format")?;
            decoded.push(byte);
        }
        decoded.push(0);
    }

    let (first, rest) = decoded
        .split_first()
        .ok_or("There are no names or comments to export")?;
    if decoded.len() > MAX_DECODED_BYTES {
        return Err("Decoded HIEW binary Names size is out of bounds".into());
    }
    // A BriefLZ stream may use literal tokens throughout. The first byte is
    // implicit. Each later group has a zero tag followed by its literal bytes.
    let packed_length = decoded.len() + rest.len().div_ceil(TAG_BITS) * size_of::<u16>();
    let mut packed = Vec::with_capacity(HEADER_SIZE + packed_length);
    packed.extend_from_slice(HEADER);
    packed.extend_from_slice(&(decoded.len() as u32).to_le_bytes());
    packed.extend_from_slice(&(packed_length as u32).to_le_bytes());
    packed.extend_from_slice(&checksum(&decoded).to_le_bytes());
    packed.push(*first);
    for group in rest.chunks(TAG_BITS) {
        packed.extend_from_slice(&0_u16.to_le_bytes());
        packed.extend_from_slice(group);
    }
    Ok(packed)
}

/// HIEW folds the trailing bytes into the initial value and then combines
/// little-endian words in file order using wrapping arithmetic.
fn checksum(decoded: &[u8]) -> u32 {
    let (words, tail) = decoded.as_chunks::<4>();
    let seed = tail.iter().enumerate().fold(0, |value, (index, &byte)| {
        value | (u32::from(byte) << (3 + 9 * index))
    });
    words.iter().fold(seed, |value, &word| {
        value
            .rotate_left(1)
            .wrapping_add(value)
            .wrapping_add(u32::from_le_bytes(word))
    })
}

struct Tags<'a> {
    remaining: &'a [u8],
    tag: u16,
    unused_bits: usize,
}

impl Tags<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&first, remaining) = self.remaining.split_first()?;
        self.remaining = remaining;
        Some(first)
    }

    fn bit(&mut self) -> Option<bool> {
        if self.unused_bits == 0 {
            let (tag, remaining) = self.remaining.split_first_chunk::<2>()?;
            self.tag = u16::from_le_bytes(*tag);
            self.remaining = remaining;
            self.unused_bits = TAG_BITS;
        }
        let result = self.tag & 0x8000 != 0;
        self.tag <<= 1;
        self.unused_bits -= 1;
        Some(result)
    }

    fn gamma(&mut self, limit: usize) -> Option<usize> {
        let mut value = 1_usize;
        loop {
            value = value
                .checked_mul(2)?
                .checked_add(usize::from(self.bit()?))?;
            if value > limit {
                return None;
            }
            if !self.bit()? {
                return Some(value);
            }
        }
    }
}

// BriefLZ bitstream reference: https://github.com/jibsen/brieflz/tree/v1.3.0
fn unpack(packed: &[u8], original_length: usize) -> Option<Vec<u8>> {
    let (&first, remaining) = packed.split_first()?;
    let mut bits = Tags {
        remaining,
        tag: 0,
        unused_bits: 0,
    };
    let mut decoded = Vec::with_capacity(original_length);
    decoded.push(first);
    while decoded.len() < original_length {
        if !bits.bit()? {
            decoded.push(bits.byte()?);
            continue;
        }
        let length = bits
            .gamma(original_length)?
            .checked_add(MATCH_LENGTH_BIAS)?;
        let upper = bits.gamma(original_length / 256 + 2)?.checked_sub(2)?;
        let distance = upper * 256 + usize::from(bits.byte()?) + 1;
        let start = decoded.len().checked_sub(distance)?;
        if length > original_length - decoded.len() {
            return None;
        }
        for index in start..start + length {
            decoded.push(*decoded.get(index)?);
        }
    }
    // The encoder can flush the terminal 1 as a new word if the final
    // data token consumes the last bit of the preceding tag.
    let terminal_word = bits.unused_bits == 0 && bits.remaining == [0x00, 0x80];
    (bits.remaining.is_empty() || terminal_word).then_some(decoded)
}

#[cfg(test)]
mod tests {
    use super::super::{ImportChoice, NameFormat, parse as parse_transfer};
    use super::*;
    use crate::{Document, Editor, MemorySource, annotations::AnnotationValue};

    macro_rules! reference_fixture {
        ($file:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/hiew_names/",
                $file
            ))
        };
    }

    #[test]
    fn reads_original_hiew_names_across_checksum_tail_lengths() {
        let fixtures: &[(&[u8], u64, &str)] = &[
            (reference_fixture!("rawone.names"), 4, "AlphaMix"),
            (reference_fixture!("address.names"), 5, "AlphaMix"),
            (reference_fixture!("char-0.names"), 4, "BlphaMix"),
            (reference_fixture!("char-1.names"), 4, "AmphaMix"),
            (reference_fixture!("char-2.names"), 4, "AlqhaMix"),
            (reference_fixture!("char-3.names"), 4, "AlpiaMix"),
            (reference_fixture!("char-4.names"), 4, "AlphbMix"),
            (reference_fixture!("char-5.names"), 4, "AlphaNix"),
            (reference_fixture!("char-6.names"), 4, "AlphaMjx"),
            (reference_fixture!("lastp.names"), 4, "AlphaMip"),
            (reference_fixture!("lasty.names"), 4, "AlphaMiy"),
            (reference_fixture!("lastz.names"), 4, "AlphaMiz"),
            (reference_fixture!("oem.names"), 4, "Cafeé"),
            (reference_fixture!("tokenmixq.names"), 4, "TokenMixQ"),
            (reference_fixture!("wire00009.names"), 4, "Wire00009"),
            (reference_fixture!("wire007.names"), 4, "Wire007"),
            (reference_fixture!("wire06.names"), 4, "Wire06"),
        ];
        let mut tail_lengths = [false; 4];
        for &(fixture, offset, name) in fixtures {
            let decoded_size = u32::from_le_bytes(fixture[20..24].try_into().unwrap()) as usize;
            tail_lengths[decoded_size % 4] = true;
            let parsed = parse_transfer(fixture, NameFormat::BinaryNames).unwrap();
            assert_eq!(parsed.entries.len(), 1, "{name}");
            assert_eq!(parsed.entries[0].address, Address::File(offset), "{name}");
            assert_eq!(parsed.entries[0].value, AnnotationValue::Name(name.into()));
        }
        assert_eq!(tail_lengths, [true; 4]);
    }

    #[test]
    fn matches_hiew_text_exports_at_the_original_file_and_virtual_offsets() {
        struct ReferenceCase {
            input: &'static [u8],
            binary: &'static [u8],
            namet: &'static [u8],
            offsets: &'static [u64],
        }
        let cases = [
            ReferenceCase {
                input: reference_fixture!("raw.bin"),
                binary: reference_fixture!("rawone.names"),
                namet: reference_fixture!("rawone.namet"),
                offsets: &[4],
            },
            ReferenceCase {
                input: reference_fixture!("raw.bin"),
                binary: reference_fixture!("rawmany.names"),
                namet: reference_fixture!("rawmany.namet"),
                offsets: &[4, 4, 0x10],
            },
            ReferenceCase {
                input: reference_fixture!("pe.bin"),
                binary: reference_fixture!("pe.names"),
                namet: reference_fixture!("pe.namet"),
                offsets: &[0x400, 0x800],
            },
        ];
        for ReferenceCase {
            input,
            binary,
            namet,
            offsets,
        } in cases
        {
            let mut editor = Editor::new(Document::new(MemorySource::new(input.to_vec())), true);
            let preview = editor
                .preview_name_transfer(parse_transfer(binary, NameFormat::BinaryNames).unwrap())
                .unwrap();
            assert_eq!(
                preview
                    .rows()
                    .map(|(anchor, _)| anchor.offset.expect("file-backed fixture"))
                    .collect::<Vec<_>>(),
                offsets
            );
            let expected = editor
                .preview_name_transfer(parse_transfer(namet, NameFormat::Namet).unwrap())
                .unwrap();
            assert_eq!(
                preview.rows().collect::<Vec<_>>(),
                expected.rows().collect::<Vec<_>>()
            );
            editor
                .apply_name_transfer(&preview, ImportChoice::Merge)
                .unwrap();
            assert_eq!(editor.export_names(NameFormat::Namet).unwrap(), namet);
            assert_eq!(editor.document().source().as_slice(), input);
        }
    }

    fn envelope(decoded: &[u8], packed: &[u8]) -> Vec<u8> {
        [
            HEADER.as_slice(),
            &(decoded.len() as u32).to_le_bytes(),
            &(packed.len() as u32).to_le_bytes(),
            &checksum(decoded).to_le_bytes(),
            packed,
        ]
        .concat()
    }

    fn literal_envelope(decoded: &[u8]) -> Vec<u8> {
        let mut packed = vec![decoded[0]];
        for bytes in decoded[1..].chunks(16) {
            packed.extend([0, 0]);
            packed.extend(bytes);
        }
        envelope(decoded, &packed)
    }

    #[test]
    fn matches_hiew_checksum_for_all_four_trailing_byte_lengths() {
        // The text and addresses were generated for the HIEW 8.63 observation.
        // Only the observed checksum values are retained here.
        for (text, expected) in [
            (&b"Wire06"[..], 0x5772_35d1),
            (b"Wire007", 0x8e6c_35d1),
            (b"AlphaMix", 0xba93_5494),
            (b"Wire00009", 0x888d_3f51),
            (b"Cafe\x82", 0x673c_f85c),
        ] {
            let decoded = [&4_u64.to_le_bytes()[..], &[0], text, &[0]].concat();
            assert_eq!(checksum(&decoded), expected, "{text:?}");
        }
    }

    #[test]
    fn decodes_an_overlapping_brief_lz_match_and_rejects_bad_distances() {
        let decoded = b"\x04\0\0\0\0\0\0\0\0Probe\0";
        // Two literals, a seven-byte copy one byte back, then six literals.
        let packed = b"\x04\x00\x58\x00\x00Probe\0";
        assert_eq!(unpack(packed, decoded.len()).as_deref(), Some(&decoded[..]));
        assert_eq!(parse(&envelope(decoded, packed)).unwrap().entries.len(), 1);
        let mut bad = *packed;
        bad[4] = 8;
        assert!(parse(&envelope(decoded, &bad)).is_err());
        assert!(parse(&envelope(decoded, &packed[..packed.len() - 1])).is_err());
    }

    #[test]
    fn consumes_only_a_complete_terminal_tag_at_a_brief_lz_word_boundary() {
        // Header fields and payload are fixed. BriefLZ v1.3.0 produced the
        // packed bytes independently from the file-offset 4 name Wire007.
        let fixture = reference_fixture!("brieflz-wire007.names");
        let imported = parse_transfer(fixture, NameFormat::BinaryNames)
            .expect("a standalone terminal tag is valid at a word boundary");
        assert_eq!(imported.entries[0].address, Address::File(4));
        assert_eq!(imported.entries[0].value.text(), Some("Wire007"));

        let mut wrong_tag = fixture.to_vec();
        wrong_tag[fixture.len() - 1] = 0x40;
        assert!(parse(&wrong_tag).is_err());

        let mut trailing = fixture.to_vec();
        trailing.push(0);
        trailing[24] += 1;
        assert!(parse(&trailing).is_err());

        let decoded = b"\x04\0\0\0\0\0\0\0\0Probe\0";
        let packed = b"\x04\x00\x58\x00\x00Probe\0\0\x80";
        assert!(parse(&envelope(decoded, packed)).is_err());
    }

    #[test]
    fn rejects_bad_envelopes_records_and_bounded_sizes_before_review() {
        let valid = literal_envelope(b"\x04\0\0\0\0\0\0\0\0Label\0");
        for (position, message) in [(14, "signature or version"), (28, "checksum")] {
            let mut altered = valid.clone();
            altered[position] ^= 1;
            assert!(parse(&altered).unwrap_err().to_string().contains(message));
        }
        let mut oversized = valid.clone();
        oversized[20..24].copy_from_slice(&((MAX_DECODED_BYTES + 1) as u32).to_le_bytes());
        assert!(parse(&oversized).unwrap_err().to_string().contains("size"));
        let mut truncated = valid.clone();
        truncated.pop();
        assert!(
            parse(&truncated)
                .unwrap_err()
                .to_string()
                .contains("packed size")
        );
        let mut trailing = valid;
        trailing.push(0);
        let length = trailing.len() - HEADER_SIZE;
        trailing[24..28].copy_from_slice(&(length as u32).to_le_bytes());
        assert!(
            parse(&trailing)
                .unwrap_err()
                .to_string()
                .contains("BriefLZ")
        );
        for (decoded, message) in [
            (&b"\x04\0\0\0\0\0\0\0\x04Label\0"[..], "record flags"),
            (b"\x04\0\0\0\0\0\0\0\0Label", "terminator"),
            (b"\x04\0\0\0\0\0\0\0\0\x1bLabel\0", "control"),
            (
                b"\x04\0\0\0\0\0\0\0\0One\0\x04\0\0\0\0\0\0\0\0Two\0",
                "Conflicting records",
            ),
        ] {
            assert!(
                parse(&literal_envelope(decoded))
                    .unwrap_err()
                    .to_string()
                    .contains(message),
                "{message}"
            );
        }
        let repeated = b"\x04\0\0\0\0\0\0\0\0Label\0".repeat(MAX_ANNOTATIONS + 1);
        assert!(
            parse(&literal_envelope(&repeated))
                .unwrap_err()
                .to_string()
                .contains("16384 entries")
        );
    }
}
