//! Conservative bounded evidence. Ambiguous legacy bytes are never presented
//! as a confidently identified code page and no statistical confidence is made up.

use crate::{ByteSource, Document, DocumentRevision, Error, formats::FileRange};

use super::{DecodeStatus, Decoder, EncodingId, MAX_DECODE_UNITS, statistical};

/// Maximum input bytes for one contiguous detection sample.
pub const MAX_DETECTION_BYTES: usize = 65_536;
/// Prefix read budget for automatic Text view detection.
pub const AUTO_SAMPLE_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DetectionEvidence {
    Bom,
    Utf8Validity,
    Utf16Structure,
    Utf32Structure,
    StatisticalLegacy,
    AsciiCompatible,
    Binary,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Detection {
    pub encoding: Option<EncodingId>,
    pub evidence: DetectionEvidence,
    pub sampled_bytes: usize,
    pub malformed: bool,
}

impl Detection {
    pub const fn explanation(self) -> &'static str {
        match self.evidence {
            DetectionEvidence::Bom if self.malformed => {
                "Unicode BOM; malformed or truncated content in the sample"
            }
            DetectionEvidence::Bom => "Unicode byte-order marker",
            DetectionEvidence::Utf8Validity => {
                "Valid non-ASCII UTF-8 sample; legacy encodings may be ambiguous"
            }
            DetectionEvidence::Utf16Structure => {
                "Consistent UTF-16 structure and byte-position NUL pattern; heuristic"
            }
            DetectionEvidence::Utf32Structure => {
                "Consistent UTF-32 structure and byte-position NUL pattern; heuristic"
            }
            DetectionEvidence::StatisticalLegacy => {
                "Statistical legacy suggestion based on native code-page checks"
            }
            DetectionEvidence::AsciiCompatible => {
                "ASCII-compatible bytes; several encodings are indistinguishable"
            }
            DetectionEvidence::Binary => {
                "Binary signature or control-byte structure; select a text range or encoding manually"
            }
            DetectionEvidence::Unknown => {
                "Insufficient or ambiguous evidence; select an encoding manually"
            }
        }
    }
}

/// Inspect deterministic evidence in a contiguous region prefix. `complete`
/// says whether the input reaches the region end. A sample limit is not EOF.
/// Call this only for Auto or explicit detection, never over a manual selection.
pub fn detect(bytes: &[u8], complete: bool) -> Detection {
    let input = &bytes[..bytes.len().min(MAX_DETECTION_BYTES)];
    let complete = complete && input.len() == bytes.len();
    let result = |encoding, evidence, malformed| Detection {
        encoding,
        evidence,
        sampled_bytes: input.len(),
        malformed,
    };
    // FF FE may be only the first half of a UTF-32LE marker when the caller
    // sampled fewer than four bytes. Wait for that evidence instead of making
    // a chunk-dependent UTF-16 choice.
    if !complete
        && !input.is_empty()
        && input.len() < 4
        && [b"\xff\xfe\0\0", b"\0\0\xfe\xff"]
            .iter()
            .any(|marker| marker.starts_with(input))
    {
        return result(None, DetectionEvidence::Unknown, false);
    }
    let marker = if input.starts_with(b"\xff\xfe\0\0") {
        Some(EncodingId::UTF32LE)
    } else if input.starts_with(b"\0\0\xfe\xff") {
        Some(EncodingId::UTF32BE)
    } else if input.starts_with(b"\xef\xbb\xbf") {
        Some(EncodingId::UTF8)
    } else if input.starts_with(b"\xff\xfe") {
        Some(EncodingId::UTF16LE)
    } else if input.starts_with(b"\xfe\xff") {
        Some(EncodingId::UTF16BE)
    } else {
        None
    };
    if let Some(id) = marker {
        return result(
            Some(id),
            DetectionEvidence::Bom,
            !valid_text(id, input, complete).0,
        );
    }
    if input.is_empty() {
        return result(None, DetectionEvidence::Unknown, false);
    }
    if binary_signature(input) {
        return result(None, DetectionEvidence::Binary, false);
    }
    // Structure is considered before ASCII because little-endian Unicode often
    // contains only ASCII-valued bytes. Require enough complete, varied scalars.
    if input.len() >= 32 {
        for id in [EncodingId::UTF32LE, EncodingId::UTF32BE] {
            if structural(id, input, complete, 4) {
                return result(Some(id), DetectionEvidence::Utf32Structure, false);
            }
        }
        for id in [EncodingId::UTF16LE, EncodingId::UTF16BE] {
            if structural(id, input, complete, 2) {
                return result(Some(id), DetectionEvidence::Utf16Structure, false);
            }
        }
    }
    let controls = input
        .iter()
        .filter(|&&byte| byte < 0x20 && !matches!(byte, b'\r' | b'\n' | b'\t'))
        .count();
    if controls != 0 && controls * 20 >= input.len() {
        return result(None, DetectionEvidence::Binary, false);
    }
    if input.is_ascii() {
        return result(
            Some(EncodingId::UTF8),
            DetectionEvidence::AsciiCompatible,
            false,
        );
    }
    let utf8_valid = match std::str::from_utf8(input) {
        Ok(_) => true,
        Err(error) => !complete && error.error_len().is_none() && error.valid_up_to() != 0,
    };
    if utf8_valid {
        return result(
            Some(EncodingId::UTF8),
            DetectionEvidence::Utf8Validity,
            false,
        );
    }
    result(None, DetectionEvidence::Unknown, false)
}

/// Apply the qualified legacy policy after deterministic evidence has abstained.
pub fn detect_auto(bytes: &[u8], complete: bool) -> Detection {
    let input = &bytes[..bytes.len().min(MAX_DETECTION_BYTES)];
    let complete = complete && input.len() == bytes.len();
    let baseline = detect(input, complete);
    if baseline.evidence != DetectionEvidence::Unknown {
        return baseline;
    }
    match statistical::suggest(input, complete) {
        Some(encoding) => Detection {
            encoding: Some(encoding),
            evidence: DetectionEvidence::StatisticalLegacy,
            ..baseline
        },
        None => baseline,
    }
}

/// Evidence for the exact document revision and physical range that were inspected.
#[derive(Clone, Debug)]
pub struct ScopedDetection {
    pub revision: DocumentRevision,
    pub scope: FileRange,
    pub sample: FileRange,
    pub complete: bool,
    pub result: Detection,
}

/// Inspect the prefix of a physical range, bounded by the call site's read
/// budget and the detector limit. The range end is the end of this input.
pub fn detect_range<S: ByteSource>(
    document: &mut Document<S>,
    scope: FileRange,
    sample_limit: usize,
) -> Result<ScopedDetection, Error> {
    document.check_range(scope.offset, scope.len)?;
    let revision = document.revision()?;
    let capacity = scope.len.min(sample_limit.min(MAX_DETECTION_BYTES) as u64) as usize;
    let mut buffer = vec![0; capacity];
    let count = document.read_at(scope.offset, &mut buffer)?;
    let complete = count as u64 == scope.len;
    Ok(ScopedDetection {
        revision,
        scope,
        sample: FileRange {
            offset: scope.offset,
            len: count as u64,
        },
        complete,
        result: detect_auto(&buffer[..count], complete),
    })
}

fn binary_signature(bytes: &[u8]) -> bool {
    [
        b"MZ".as_slice(),
        b"\x7fELF",
        b"PK\x03\x04",
        b"\x89PNG\r\n\x1a\n",
        b"%PDF-",
        b"\xfe\xed\xfa\xce",
        b"\xce\xfa\xed\xfe",
        b"\xfe\xed\xfa\xcf",
        b"\xcf\xfa\xed\xfe",
        b"\xca\xfe\xba\xbe",
        b"\xbe\xba\xfe\xca",
        b"\x1f\x8b",
    ]
    .iter()
    .any(|signature| bytes.starts_with(signature))
}

fn valid_text(id: EncodingId, input: &[u8], complete: bool) -> (bool, usize, usize, usize) {
    let mut valid = true;
    let mut count = 0;
    let mut printable = 0;
    let mut distinct = [false; 128];
    let progress = Decoder::new(id, 0).feed_with(input, complete, MAX_DECODE_UNITS, |unit| {
        valid &= unit.is_valid();
        if unit.status == DecodeStatus::Bom {
            return;
        }
        for character in unit.text.chars() {
            count += 1;
            if !super::is_display_control(character) || matches!(character, '\n' | '\r' | '\t') {
                printable += 1;
            }
            if character.is_ascii() {
                distinct[character as usize] = true;
            }
        }
    });
    (
        valid && progress.is_ok(),
        count,
        printable,
        distinct.into_iter().filter(|seen| *seen).count(),
    )
}

fn structural(id: EncodingId, input: &[u8], complete: bool, width: usize) -> bool {
    let (valid, count, printable, distinct) = valid_text(id, input, complete);
    if !valid || count < 8 || printable * 10 < count * 9 || distinct < 4 {
        return false;
    }
    let little = matches!(id, EncodingId::UTF16LE | EncodingId::UTF32LE);
    let low = if little { 0 } else { width - 1 };
    let units = input.len() / width;
    let mut high_zero = 0;
    let mut low_nonzero = 0;
    for unit in input.chunks_exact(width) {
        low_nonzero += usize::from(unit[low] != 0);
        high_zero += unit
            .iter()
            .enumerate()
            .filter(|(index, byte)| *index != low && **byte == 0)
            .count();
    }
    // Deliberately abstain on non-Latin UTF-16 lacking this evidence, zero
    // padding, repeated tiny alphabets and isolated NUL-delimited fragments.
    low_nonzero * 10 >= units * 9 && high_zero * 10 >= units * (width - 1) * 9
}
