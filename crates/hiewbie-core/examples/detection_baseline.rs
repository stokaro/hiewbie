//! Run the production deterministic detector on a selected frozen corpus split.

use std::{
    env,
    fs::File,
    io::{self, Read},
    path::{Component, Path},
};

use hiewbie_core::encoding::{
    self, DecodeStatus, Decoder, EncodingId, MAX_DECODE_BYTES, MAX_DECODE_UNITS,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Manifest {
    schema: u32,
    corpus: String,
    samples: Vec<Sample>,
}

#[derive(Deserialize)]
struct Sample {
    id: String,
    source_group: String,
    split: String,
    file: String,
    bytes: usize,
    sha256: String,
    complete_sample: bool,
    expected_class: String,
    exact_profile: Option<String>,
    reference_utf8_file: Option<String>,
    reference_utf8_sha256: Option<String>,
}

#[derive(Serialize)]
struct Observation<'a> {
    id: &'a str,
    source_group: &'a str,
    sample_sha256: &'a str,
    expected_class: &'a str,
    exact_profile: Option<&'a str>,
    source_mapping_agrees: Option<bool>,
    suggested_profile: Option<&'static str>,
    evidence: String,
    sampled_bytes: usize,
    complete_sample: bool,
    malformed: bool,
    compatible_text: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    compatible_profiles: Option<Vec<&'static str>>,
}

fn bounded_file(root: &Path, name: &str, limit: usize) -> io::Result<Vec<u8>> {
    let path = Path::new(name);
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Normal(part)) if part == name)
        || parts.next().is_some()
    {
        return Err(io::Error::other(format!("invalid corpus file name {name}")));
    }
    let mut bytes = Vec::new();
    File::open(root.join(path))?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other(format!(
            "corpus file exceeds limit: {name}"
        )));
    }
    Ok(bytes)
}

fn verified_file(root: &Path, name: &str, sha256: &str, limit: usize) -> io::Result<Vec<u8>> {
    let bytes = bounded_file(root, name, limit)?;
    let actual: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != sha256 {
        return Err(io::Error::other(format!("corpus hash mismatch: {name}")));
    }
    Ok(bytes)
}

fn matches_text(id: EncodingId, bytes: &[u8], complete: bool, reference: &str) -> bool {
    let mut decoded = String::new();
    let mut valid = true;
    let progress = Decoder::new(id, 0).feed_with(bytes, complete, MAX_DECODE_UNITS, |unit| {
        valid &= unit.is_valid();
        if unit.status != DecodeStatus::Bom {
            decoded.push_str(unit.text.as_str());
        }
    });
    valid
        && progress.is_ok_and(|progress| {
            progress.consumed == bytes.len() && (!complete || progress.finished)
        })
        && decoded == reference
}

fn evaluate<'a>(root: &Path, sample: &'a Sample, full_matrix: bool) -> io::Result<Observation<'a>> {
    let bytes = verified_file(root, &sample.file, &sample.sha256, MAX_DECODE_BYTES)?;
    if bytes.len() != sample.bytes {
        return Err(io::Error::other(format!(
            "corpus size mismatch: {}",
            sample.file
        )));
    }
    let reference = match (&sample.reference_utf8_file, &sample.reference_utf8_sha256) {
        (Some(file), Some(hash)) => Some(
            String::from_utf8(verified_file(root, file, hash, 4 * MAX_DECODE_BYTES)?)
                .map_err(io::Error::other)?,
        ),
        (None, None) => None,
        _ => return Err(io::Error::other("incomplete corpus text reference")),
    };
    let expected = sample
        .exact_profile
        .as_deref()
        .map(|name| {
            encoding::resolve(name)
                .ok_or_else(|| io::Error::other(format!("unknown profile {name}")))
        })
        .transpose()?;
    let detection = encoding::detect(&bytes, sample.complete_sample);
    let matches_reference = |id, text| matches_text(id, &bytes, sample.complete_sample, text);
    let compatible_profiles = reference.as_deref().filter(|_| full_matrix).map(|text| {
        encoding::profiles()
            .iter()
            .filter(|profile| matches_reference(profile.id, text))
            .map(|profile| profile.id.as_str())
            .collect()
    });

    Ok(Observation {
        id: &sample.id,
        source_group: &sample.source_group,
        sample_sha256: &sample.sha256,
        expected_class: &sample.expected_class,
        exact_profile: sample.exact_profile.as_deref(),
        source_mapping_agrees: expected
            .zip(reference.as_deref())
            .map(|(id, text)| matches_reference(id, text)),
        suggested_profile: detection.encoding.map(EncodingId::as_str),
        evidence: format!("{:?}", detection.evidence),
        sampled_bytes: detection.sampled_bytes,
        complete_sample: sample.complete_sample,
        malformed: detection.malformed,
        compatible_text: detection
            .encoding
            .zip(reference.as_deref())
            .map(|(id, text)| matches_reference(id, text)),
        compatible_profiles,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let usage = || io::Error::other("detection_baseline CORPUS_DIR SPLIT [--profile-matrix]");
    let root = args.next().ok_or_else(usage)?;
    let split = args.next().ok_or_else(usage)?;
    let full_matrix = match args.next() {
        None => false,
        Some(flag) if flag == "--profile-matrix" => true,
        Some(_) => return Err(usage().into()),
    };
    if args.next().is_some() {
        return Err(usage().into());
    }
    let root = Path::new(&root);
    let manifest: Manifest =
        serde_json::from_slice(&bounded_file(root, "manifest.json", 4 << 20)?)?;
    if manifest.schema != 1 {
        return Err(io::Error::other("unknown corpus manifest schema").into());
    }
    let observations = manifest
        .samples
        .iter()
        .filter(|sample| split == sample.split.as_str())
        .map(|sample| evaluate(root, sample, full_matrix))
        .collect::<io::Result<Vec<_>>>()?;
    if observations.is_empty() {
        return Err(io::Error::other("requested split has no samples").into());
    }
    let mut report = serde_json::json!({
        "corpus": manifest.corpus,
        "split": split.to_str(),
        "detector": "hiewbie-deterministic",
        "observations": observations,
    });
    if full_matrix {
        report["catalog"] = encoding::profiles()
            .iter()
            .map(|profile| serde_json::json!({"id": profile.id.as_str(), "aliases": profile.aliases}))
            .collect();
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
