#!/usr/bin/env python3
"""Capture single guesses or rankings from the standalone Rust detectors."""

import argparse
import json
from pathlib import Path
import subprocess

from corpus_inputs import observation_fields, read_split, verified_bytes


DETECTORS = {
    "chardetng": "1.0.0", "charset-normalizer": "1.1.0",
    "chardetng-policy": "1.0.0", "chardetng-policy-v2": "1.0.0",
}


def observe(probe, detector, root, sample):
    complete = sample["complete_sample"]
    process = subprocess.run(
        [probe, detector, "eof" if complete else "prefix"],
        input=verified_bytes(root, sample), capture_output=True, timeout=30,
    )
    if process.returncode != 0:
        reason = process.stderr.decode("utf-8", errors="replace").strip()
        raise ValueError(f"{sample['id']}: probe exited with {process.returncode}: {reason}")
    outcome = json.loads(process.stdout)
    if outcome["complete_sample"] != complete:
        raise ValueError(f"{sample['id']}: probe changed the EOF flag")
    return {**observation_fields(sample), **outcome["result"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path, help="compiled standalone Rust probe")
    parser.add_argument("detector", choices=DETECTORS)
    parser.add_argument("corpus_dir", type=Path)
    parser.add_argument("split")
    args = parser.parse_args()
    corpus, samples = read_split(args.corpus_dir, args.split)
    probe = args.probe.resolve(strict=True)
    observations = [observe(probe, args.detector, args.corpus_dir, sample) for sample in samples]
    print(json.dumps({
        "corpus": corpus,
        "split": args.split,
        "detector": f"{args.detector}-{DETECTORS[args.detector]}",
        "observations": observations,
    }, indent=2))


if __name__ == "__main__":
    main()
