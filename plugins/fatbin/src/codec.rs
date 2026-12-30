//! Extraction is explicit. No operation on one stream can change sibling ranges.

use crate::records::{Entry, Kind};
use hiewbie_document_view::Source;
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use std::io::Read;

const LIMIT: usize = 1024 * 1024;
const TOO_LARGE: &str = "Image exceeds the 1 MiB extraction limit. Enter opens stored bytes.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    Stored,
    Lz4(u64),
    Zstd(u64),
}

impl Codec {
    pub fn from_fields(flags: u64, encoded: u64, decoded: u64) -> Result<Self, &'static str> {
        match (flags, encoded, decoded) {
            (0x11, 0, 0) => Ok(Self::Stored),
            (0x2011, 1.., n @ 1..) => Ok(Self::Lz4(n)),
            (0x8011, 1.., n @ 1..) => Ok(Self::Zstd(n)),
            _ => Err("unsupported flags or lengths"),
        }
    }

    pub fn extract(doc: &impl Source, entry: Entry) -> Result<Vec<u8>, &'static str> {
        let codec = entry.codec?;
        if matches!(entry.kind, Kind::Other(_)) {
            return Err("Unknown image kind. Enter opens stored bytes.");
        }
        if entry.storage.len > LIMIT as u64 {
            return Err(TOO_LARGE);
        }
        let bytes = doc
            .bytes(entry.storage, LIMIT)
            .ok_or("Cannot read image bytes")?;
        let mut output = match codec {
            Self::Stored => bytes,
            Self::Lz4(n) | Self::Zstd(n) => {
                let len = usize::try_from(n)
                    .ok()
                    .filter(|n| (1..=LIMIT).contains(n))
                    .ok_or(TOO_LARGE)?;
                let mut out = vec![0; len];
                if matches!(codec, Self::Lz4(_)) {
                    if lz4_flex::block::decompress_into(&bytes, &mut out).ok() != Some(len) {
                        return Err("Invalid LZ4 block or length");
                    }
                } else {
                    zstd(&bytes, &mut out)?;
                }
                out
            }
        };
        match entry.kind {
            Kind::Ptx => {
                // cuobjdump -xptx omits the string terminator and storage padding.
                let nonzero = output.iter().rposition(|b| *b != 0).ok_or("Empty PTX")? + 1;
                if output.len() - nonzero > 8 || output[..nonzero].contains(&0) {
                    return Err("Invalid PTX padding");
                }
                output.truncate(nonzero);
                std::str::from_utf8(&output).map_err(|_| "Invalid PTX text")?;
            }
            Kind::Cubin => {
                if !output.starts_with(b"\x7fELF\x02\x01\x01")
                    || output.len() < 64
                    || output[18..20] != [190, 0]
                {
                    return Err("No little-endian CUDA ELF64 header in this image");
                }
            }
            Kind::Nvvm | Kind::Other(_) => {}
        }
        Ok(output)
    }
}

/// Exactly one frame, bounded history, no dictionary or concatenated input.
/// Cap the number of blocks separately from their combined decoded size.
fn zstd(mut input: &[u8], output: &mut [u8]) -> Result<(), &'static str> {
    const BAD: &str = "Invalid Zstd frame or length";
    if !input.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) || input.get(4).is_none_or(|b| b & 0x0b != 0) {
        return Err(BAD);
    }
    let sized = input[4] & 0xe0 != 0;
    let mut decoder = FrameDecoder::new();
    decoder.set_max_window_size(LIMIT as u64);
    decoder.init(&mut input).map_err(|_| BAD)?;
    if sized && decoder.content_size() != output.len() as u64 {
        return Err(BAD);
    }
    let mut written = 0;
    while !decoder.is_finished() {
        let before = input.len();
        if decoder.blocks_decoded() >= 512 {
            return Err("Zstd block limit reached");
        }
        decoder
            .decode_blocks(&mut input, BlockDecodingStrategy::UptoBlocks(1))
            .map_err(|_| BAD)?;
        if input.len() >= before {
            return Err(BAD);
        }
        while decoder.can_collect() != 0 {
            let count = decoder.read(&mut output[written..]).map_err(|_| BAD)?;
            if count == 0 {
                return Err(BAD);
            }
            written += count;
        }
    }
    if written != output.len()
        || !input.is_empty()
        || decoder
            .get_checksum_from_data()
            .is_some_and(|sum| Some(sum) != decoder.get_calculated_checksum())
    {
        return Err(BAD);
    }
    Ok(())
}
