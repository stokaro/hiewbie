"""Read and verify one split of the versioned detection corpus."""

import hashlib
import json
from pathlib import Path


MAX_SAMPLE_BYTES = 65536
OBSERVATION_IDENTITY = (
    "id", "source_group", "sample_sha256", "expected_class", "exact_profile", "complete_sample",
)


def match_observations(baseline, candidate):
    """Join observations only when both reports describe the same input bytes."""
    detector = candidate["detector"]
    if any(baseline[key] != candidate[key] for key in ("corpus", "split")):
        raise ValueError(f"corpus or split differs for {detector}")
    references = baseline["observations"]
    observations = candidate["observations"]
    suggestions = {row["id"]: row for row in observations}
    if len(suggestions) != len(observations) or len({row["id"] for row in references}) != len(references):
        raise ValueError(f"duplicate sample in reports for {detector}")
    if {row["id"] for row in references} != suggestions.keys():
        raise ValueError(f"sample coverage differs for {detector}")
    for expected in references:
        observed = suggestions[expected["id"]]
        if any(expected[key] != observed[key] for key in OBSERVATION_IDENTITY):
            raise ValueError(f"sample identity differs for {detector}: {expected['id']}")
        yield expected, observed


def read_split(root, split):
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    if manifest["schema"] != 1:
        raise ValueError("unknown corpus manifest schema")
    samples = [sample for sample in manifest["samples"] if sample["split"] == split]
    if not samples:
        raise ValueError("requested split has no samples")
    if len({sample["id"] for sample in samples}) != len(samples):
        raise ValueError("duplicate sample identity in requested split")
    return manifest["corpus"], samples


def verified_bytes(root, sample):
    file_name = sample["file"]
    if Path(file_name).name != file_name or file_name in ("", ".", ".."):
        raise ValueError(f"invalid corpus file name: {file_name}")
    with (root / file_name).open("rb") as source:
        data = source.read(MAX_SAMPLE_BYTES + 1)
    if len(data) > MAX_SAMPLE_BYTES or len(data) != sample["bytes"]:
        raise ValueError(f"corpus size mismatch: {file_name}")
    if hashlib.sha256(data).hexdigest() != sample["sha256"]:
        raise ValueError(f"corpus hash mismatch: {file_name}")
    return data


def observation_fields(sample):
    fields = {name: sample[name] for name in (
        "id", "source_group", "expected_class", "exact_profile", "complete_sample",
    )}
    fields["sample_sha256"] = sample["sha256"]
    return fields
