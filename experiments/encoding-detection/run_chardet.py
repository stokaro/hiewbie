#!/usr/bin/env python3
"""Capture rankings from the pinned development-only chardet baseline."""

import argparse
import hashlib
import json
from pathlib import Path

import chardet


VERSION = "7.7.0"
MAX_SAMPLE_BYTES = 65536


def observe(root, sample):
    file_name = sample["file"]
    if Path(file_name).name != file_name or file_name in ("", ".", ".."):
        raise ValueError(f"invalid corpus file name: {file_name}")
    with (root / file_name).open("rb") as source:
        data = source.read(MAX_SAMPLE_BYTES + 1)
    if len(data) > MAX_SAMPLE_BYTES or len(data) != sample["bytes"]:
        raise ValueError(f"corpus size mismatch: {file_name}")
    if hashlib.sha256(data).hexdigest() != sample["sha256"]:
        raise ValueError(f"corpus hash mismatch: {file_name}")

    return {
        "id": sample["id"],
        "source_group": sample["source_group"],
        "expected_class": sample["expected_class"],
        "exact_profile": sample["exact_profile"],
        "complete_sample": sample["complete_sample"],
        "ranked": chardet.detect_all(
            data, ignore_threshold=True, max_bytes=MAX_SAMPLE_BYTES,
            prefer_superset=False, compat_names=False,
        ),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus_dir", type=Path)
    parser.add_argument("split")
    args = parser.parse_args()
    if chardet.__version__ != VERSION:
        raise ValueError(f"expected chardet {VERSION}, got {chardet.__version__}")

    manifest = json.loads((args.corpus_dir / "manifest.json").read_text(encoding="utf-8"))
    if manifest["schema"] != 1:
        raise ValueError("unknown corpus manifest schema")
    observations = [observe(args.corpus_dir, sample) for sample in manifest["samples"]
                    if sample["split"] == args.split]
    if not observations:
        raise ValueError("requested split has no samples")
    print(json.dumps({
        "corpus": manifest["corpus"],
        "split": args.split,
        "detector": f"chardet-{VERSION}",
        "observations": observations,
    }, indent=2))


if __name__ == "__main__":
    main()
