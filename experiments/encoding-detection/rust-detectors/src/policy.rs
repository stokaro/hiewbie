//! Development-only admission policies for frozen encoding evaluations.

use hiewbie_core::encoding::{self, Detection, DetectionEvidence, EncodingId};
use serde_json::{Value, json};

use super::{MAX_SAMPLE_BYTES, guess_chardetng};

const MIN_SAMPLE_BYTES: usize = 256;
const WINDOWS: &str = "windows-1250";
const ISO: &str = "iso-8859-2";
const RIVALS: [&str; 2] = ["cp852", "mac-centraleurope"];

#[derive(Clone, Copy)]
pub enum Policy {
    V1,
    V2,
}

impl Policy {
    fn identifier(self) -> &'static str {
        match self {
            Self::V1 => "central-europe-v1",
            Self::V2 => "central-europe-v2",
        }
    }
}

fn text_character(profile: EncodingId, byte: u8) -> Result<char, &'static str> {
    let character = encoding::decode_byte(profile, byte).ok_or("undefined-byte")?;
    if character.is_control() && !matches!(character, '\r' | '\n' | '\t') {
        return Err("non-text-control");
    }
    Ok(character)
}

fn validate(bytes: &[u8], selected: EncodingId, sibling: EncodingId) -> &'static str {
    let mut distinct = false;
    for &byte in bytes {
        let character = match text_character(selected, byte) {
            Ok(character) => character,
            Err(reason) => return reason,
        };
        distinct |= encoding::decode_byte(sibling, byte) != Some(character);
    }
    if distinct {
        "accepted"
    } else {
        "indistinguishable-profiles"
    }
}

fn atypical_symbols(bytes: &[u8], encoding: EncodingId) -> Result<usize, &'static str> {
    let mut count = 0;
    for &byte in bytes {
        let character = text_character(encoding, byte)?;
        if !character.is_ascii()
            && !character.is_alphabetic()
            && !matches!(
                character,
                '\u{00a0}'
                    | '\u{00ad}'
                    | '‐'
                    | '–'
                    | '—'
                    | '„'
                    | '“'
                    | '”'
                    | '«'
                    | '»'
                    | '‹'
                    | '›'
                    | '…'
                    | '’'
                    | '‘'
            )
        {
            count += 1;
        }
    }
    Ok(count)
}

fn rival_check(bytes: &[u8], selected: EncodingId) -> &'static str {
    let atypical = match atypical_symbols(bytes, selected) {
        Ok(count) => count,
        Err(reason) => return reason,
    };
    if atypical == 0 {
        return "accepted";
    }
    for rival in RIVALS {
        let Some(profile) = encoding::resolve(rival) else {
            return "unavailable-profile";
        };
        if atypical_symbols(bytes, profile).is_ok_and(|count| count < atypical) {
            return "alternative-fewer-atypical-symbols";
        }
    }
    "accepted"
}

fn admit(bytes: &[u8], guess: &str, policy: Policy) -> (Option<&'static str>, &'static str) {
    let (selected_name, sibling) = match guess {
        value if value.eq_ignore_ascii_case(WINDOWS) => (WINDOWS, ISO),
        value if value.eq_ignore_ascii_case(ISO) => (ISO, WINDOWS),
        _ => return (None, "unsupported-candidate"),
    };
    let (Some(selected), Some(other)) =
        (encoding::resolve(selected_name), encoding::resolve(sibling))
    else {
        return (None, "unavailable-profile");
    };
    let mut reason = validate(bytes, selected, other);
    if reason == "accepted" && matches!(policy, Policy::V2) {
        reason = rival_check(bytes, selected);
    }
    ((reason == "accepted").then_some(selected.as_str()), reason)
}

struct Decision {
    baseline: Detection,
    candidate: Option<&'static str>,
    encoding: Option<&'static str>,
    reason: &'static str,
}

fn decide(bytes: &[u8], complete: bool, policy: Policy) -> Decision {
    let baseline = encoding::detect(bytes, complete);
    let (candidate, encoding, reason) = if baseline.evidence != DetectionEvidence::Unknown {
        (None, None, "deterministic-evidence")
    } else if !(MIN_SAMPLE_BYTES..=MAX_SAMPLE_BYTES).contains(&bytes.len()) {
        (None, None, "sample-size")
    } else {
        let guess = guess_chardetng(bytes, complete);
        let (accepted, reason) = admit(bytes, guess, policy);
        (Some(guess), accepted, reason)
    };
    Decision {
        baseline,
        candidate,
        encoding,
        reason,
    }
}

#[cfg(feature = "measure")]
pub(crate) fn detected_for_measurement(bytes: &[u8], complete: bool) -> bool {
    let result = std::hint::black_box(decide(bytes, complete, Policy::V2));
    result.baseline.encoding.is_some() || result.encoding.is_some()
}

pub fn observe(bytes: &[u8], complete: bool, policy: Policy) -> Value {
    let decision = decide(bytes, complete, policy);
    if matches!(policy, Policy::V2) && bytes.len() <= MAX_SAMPLE_BYTES {
        // Keep the frozen evaluator as an independent admission oracle for the
        // shipped detector without altering the historical report format.
        let actual = encoding::detect_auto(bytes, complete);
        let expected = decision
            .encoding
            .or(decision.baseline.encoding.map(EncodingId::as_str));
        assert_eq!(actual.encoding.map(EncodingId::as_str), expected);
        if decision.encoding.is_some() {
            assert_eq!(actual.evidence, DetectionEvidence::StatisticalLegacy);
        } else {
            assert_eq!(actual, decision.baseline);
        }
    }
    json!({
        "format": "admission",
        "policy": policy.identifier(),
        "baseline_evidence": format!("{:?}", decision.baseline.evidence),
        "candidate": decision.candidate,
        "encoding": decision.encoding,
        "reason": decision.reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_evidence_and_sample_bounds_skip_the_candidate() {
        for bytes in [
            [b'A'; 256].as_slice(),
            &[0xFF, 0xFE, b'a', 0],
            b"MZnot text",
            &[0xFF; 255],
        ] {
            let result = observe(bytes, true, Policy::V1);
            assert!(result["candidate"].is_null(), "{result}");
            assert!(result["encoding"].is_null(), "{result}");
        }
        assert_eq!(
            observe(&[0xFF; 255], true, Policy::V1)["reason"],
            "sample-size"
        );
        assert_eq!(
            observe(&[0xFF; MAX_SAMPLE_BYTES + 1], true, Policy::V1)["reason"],
            "sample-size"
        );
    }

    #[test]
    fn admission_requires_an_exact_distinguishable_native_candidate() {
        assert_eq!(
            admit(b"letters", WINDOWS, Policy::V1),
            (None, "indistinguishable-profiles")
        );
        assert_eq!(
            admit(b"\xA5", WINDOWS, Policy::V1),
            (Some(WINDOWS), "accepted")
        );
        assert_eq!(
            admit(b"\xA5", "ISO-8859-2", Policy::V1),
            (Some(ISO), "accepted")
        );
        assert_eq!(
            admit(b"\xA5\x00", WINDOWS, Policy::V1),
            (None, "non-text-control")
        );
        assert_eq!(
            admit(b"\xA5\x81", WINDOWS, Policy::V1),
            (None, "non-text-control")
        );
        assert_eq!(
            admit(b"\xA5", "windows-1252", Policy::V1),
            (None, "unsupported-candidate")
        );
    }

    #[test]
    fn cleaner_oem_and_mac_decodings_veto_the_statistical_guess() {
        let windows = encoding::resolve(WINDOWS).unwrap();
        // Both targeted rivals decode these synthetic byte pairs as letters,
        // while Windows-1250 decodes the first byte as a non-letter symbol.
        let cp852 = encoding::resolve("cp852").unwrap();
        let mac = encoding::resolve("mac-centraleurope").unwrap();
        assert_eq!(atypical_symbols(b"\xA2a", windows), Ok(1));
        assert_eq!(atypical_symbols(b"\xA2a", cp852), Ok(0));
        assert_eq!(atypical_symbols(b"\x87a", windows), Ok(1));
        assert_eq!(atypical_symbols(b"\x87a", mac), Ok(0));
        for bytes in [b"\xA2a\xA5", b"\x87a\xA5"] {
            assert_eq!(
                admit(bytes, WINDOWS, Policy::V1),
                (Some(WINDOWS), "accepted")
            );
            assert_eq!(
                admit(bytes, WINDOWS, Policy::V2),
                (None, "alternative-fewer-atypical-symbols")
            );
        }
        assert_eq!(
            admit(b"\xA5", WINDOWS, Policy::V2),
            (Some(WINDOWS), "accepted")
        );
    }
}
