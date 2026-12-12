//! Development-only admission policy for the frozen v2 evaluation.

use hiewbie_core::encoding::{self, DetectionEvidence, EncodingId};
use serde_json::{Value, json};

use super::{MAX_SAMPLE_BYTES, guess_chardetng};

const MIN_SAMPLE_BYTES: usize = 256;
const WINDOWS: &str = "windows-1250";
const ISO: &str = "iso-8859-2";

fn validate(bytes: &[u8], selected: EncodingId, sibling: EncodingId) -> &'static str {
    let mut distinct = false;
    for &byte in bytes {
        let Some(character) = encoding::decode_byte(selected, byte) else {
            return "undefined-byte";
        };
        if character.is_control() && !matches!(character, '\r' | '\n' | '\t') {
            return "non-text-control";
        }
        distinct |= encoding::decode_byte(sibling, byte) != Some(character);
    }
    if distinct {
        "accepted"
    } else {
        "indistinguishable-profiles"
    }
}

fn admit(bytes: &[u8], guess: &str) -> (Option<&'static str>, &'static str) {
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
    let reason = validate(bytes, selected, other);
    ((reason == "accepted").then_some(selected.as_str()), reason)
}

pub(super) fn observe(bytes: &[u8], complete: bool) -> Value {
    let baseline = encoding::detect(bytes, complete);
    let (guess, accepted, reason) = if baseline.evidence != DetectionEvidence::Unknown {
        (None, None, "deterministic-evidence")
    } else if !(MIN_SAMPLE_BYTES..=MAX_SAMPLE_BYTES).contains(&bytes.len()) {
        (None, None, "sample-size")
    } else {
        let guess = guess_chardetng(bytes, complete);
        let (accepted, reason) = admit(bytes, guess);
        (Some(guess), accepted, reason)
    };
    json!({
        "format": "admission",
        "policy": "central-europe-v1",
        "baseline_evidence": format!("{:?}", baseline.evidence),
        "candidate": guess,
        "encoding": accepted,
        "reason": reason,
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
            let result = observe(bytes, true);
            assert!(result["candidate"].is_null(), "{result}");
            assert!(result["encoding"].is_null(), "{result}");
        }
        assert_eq!(observe(&[0xFF; 255], true)["reason"], "sample-size");
        assert_eq!(
            observe(&[0xFF; MAX_SAMPLE_BYTES + 1], true)["reason"],
            "sample-size"
        );
    }

    #[test]
    fn admission_requires_an_exact_distinguishable_native_candidate() {
        assert_eq!(
            admit(b"letters", WINDOWS),
            (None, "indistinguishable-profiles")
        );
        assert_eq!(admit(b"\xA5", WINDOWS), (Some(WINDOWS), "accepted"));
        assert_eq!(admit(b"\xA5", "ISO-8859-2"), (Some(ISO), "accepted"));
        assert_eq!(admit(b"\xA5\x00", WINDOWS), (None, "non-text-control"));
        assert_eq!(admit(b"\xA5\x81", WINDOWS), (None, "non-text-control"));
        assert_eq!(
            admit(b"\xA5", "windows-1252"),
            (None, "unsupported-candidate")
        );
    }
}
