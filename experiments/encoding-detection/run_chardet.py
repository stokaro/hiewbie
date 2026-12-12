#!/usr/bin/env python3
"""Capture rankings from the pinned development-only chardet baseline."""

import argparse
import json
from pathlib import Path

import chardet

from corpus_inputs import MAX_SAMPLE_BYTES, observation_fields, read_split, verified_bytes


VERSION = "7.7.0"


def observe(root, sample):
    return {
        **observation_fields(sample),
        "ranked": chardet.detect_all(
            verified_bytes(root, sample), ignore_threshold=True, max_bytes=MAX_SAMPLE_BYTES,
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

    corpus, samples = read_split(args.corpus_dir, args.split)
    observations = [observe(args.corpus_dir, sample) for sample in samples]
    print(json.dumps({
        "corpus": corpus,
        "split": args.split,
        "detector": f"chardet-{VERSION}",
        "observations": observations,
    }, indent=2))


if __name__ == "__main__":
    main()
