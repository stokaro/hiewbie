use std::io::{self, Read};

use serde_json::{Value, json};

#[cfg(feature = "policy")]
mod policy;

const MAX_SAMPLE_BYTES: usize = 65_536;

#[cfg(feature = "chardetng")]
fn guess_chardetng(bytes: &[u8], complete_sample: bool) -> &'static str {
    use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};

    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, complete_sample);
    detector.guess(None, Utf8Detection::Allow).name()
}

#[cfg(feature = "charset-normalizer")]
fn detect_charset_normalizer(bytes: &[u8]) -> io::Result<Value> {
    let matches = charset_normalizer_rs::from_bytes(bytes, None).map_err(io::Error::other)?;
    let ranked: Vec<_> = matches
        .iter()
        .map(|candidate| {
            json!({
                "encoding": candidate.encoding(),
                "equivalent_encodings": candidate.submatch().iter()
                    .map(charset_normalizer_rs::entity::CharsetMatch::encoding)
                    .collect::<Vec<_>>(),
                "chaos": candidate.chaos(),
                "coherence": candidate.coherence(),
            })
        })
        .collect();
    Ok(json!({"format": "ranked", "ranked": ranked}))
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(detector), Some(end)) = (args.next(), args.next()) else {
        return Err(io::Error::other(
            "usage: hiewbie-detection-probe DETECTOR eof|prefix",
        ));
    };
    if args.next().is_some() {
        return Err(io::Error::other("unexpected extra argument"));
    }
    let complete_sample = match end.as_str() {
        "eof" => true,
        "prefix" => false,
        _ => return Err(io::Error::other("expected eof or prefix")),
    };
    let mut bytes = Vec::new();
    io::stdin()
        .take((MAX_SAMPLE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SAMPLE_BYTES {
        return Err(io::Error::other("sample exceeds 64 KiB"));
    }

    let result: Value = match detector.as_str() {
        #[cfg(feature = "chardetng")]
        "chardetng" => Ok(json!({
            "encoding": guess_chardetng(&bytes, complete_sample),
            "format": "single-guess",
        })),
        #[cfg(feature = "policy")]
        "chardetng-policy" => Ok(policy::observe(&bytes, complete_sample, policy::Policy::V1)),
        #[cfg(feature = "policy")]
        "chardetng-policy-v2" => Ok(policy::observe(&bytes, complete_sample, policy::Policy::V2)),
        #[cfg(feature = "charset-normalizer")]
        "charset-normalizer" => detect_charset_normalizer(&bytes),
        _ => Err(io::Error::other("detector feature is unavailable")),
    }?;
    println!(
        "{}",
        json!({"complete_sample": complete_sample, "result": result})
    );
    Ok(())
}
