//! Per-document disk budgets. The memory tier keeps its existing bound.

use hiewbie_core::{MAX_SPILL_BYTES, MAX_SPILL_SEGMENTS, SpillLimits};
use serde::{Deserialize, Deserializer, Serialize, de::Error};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Spill {
    pub(super) journal: bool,
    #[serde(deserialize_with = "read_bytes")]
    bytes: usize,
    #[serde(deserialize_with = "read_segments")]
    segments: usize,
}

impl Default for Spill {
    fn default() -> Self {
        Self {
            journal: true,
            bytes: MAX_SPILL_BYTES,
            segments: MAX_SPILL_SEGMENTS,
        }
    }
}

impl From<Spill> for SpillLimits {
    fn from(spill: Spill) -> Self {
        Self {
            bytes: spill.bytes,
            segments: spill.segments,
            ..Self::default()
        }
    }
}

fn read_bytes<'de, D: Deserializer<'de>>(input: D) -> Result<usize, D::Error> {
    // A dense 1 MiB tier needs more than 2 MiB with headers and both copies.
    bound(input, "spill.bytes", 4 << 20, 2 << 30)
}

fn read_segments<'de, D: Deserializer<'de>>(input: D) -> Result<usize, D::Error> {
    // Limit index memory even when a large disk budget is available.
    bound(input, "spill.segments", 32, 131_072)
}

fn bound<'de, D: Deserializer<'de>>(
    input: D,
    name: &str,
    min: usize,
    max: usize,
) -> Result<usize, D::Error> {
    let value = usize::deserialize(input).map_err(|error| {
        D::Error::custom(format!(
            "{name} expects an integer in {min}..={max}: {error}"
        ))
    })?;
    if !(min..=max).contains(&value) {
        return Err(D::Error::custom(format!(
            "{name} must be in {min}..={max}, got {value}"
        )));
    }
    Ok(value)
}
