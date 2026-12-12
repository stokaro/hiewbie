#!/usr/bin/env python3
"""Evaluate a frozen Central European encoding admission policy."""

import argparse
from collections import Counter
import json
from pathlib import Path

from corpus_inputs import match_observations


PROFILES = ("windows-1250", "iso-8859-2")
MIN_CORRECT_SOURCE_GROUPS = 2
EVALUATIONS = {
    "central-europe-v1": (
        "chardetng-policy-1.0.0", "hiewbie-document-seed-v2", 99,
        "hiewbie-encoding-controls-v2", 18,
    ),
    "central-europe-v2": (
        "chardetng-policy-v2-1.0.0", "hiewbie-central-europe-v3", 80,
        "hiewbie-encoding-controls-v3", 28,
    ),
}


def paired_reports(baseline, policy, policy_name, detector):
    if baseline["detector"] != "hiewbie-deterministic" or policy["detector"] != detector:
        raise ValueError("unexpected detector in the policy comparison")
    for expected, observed in match_observations(baseline, policy):
        if observed["policy"] != policy_name or observed["format"] != "admission":
            raise ValueError(f"unexpected policy identifier for {expected['id']}")
        if expected["evidence"] != observed["baseline_evidence"]:
            raise ValueError(f"baseline result differs for {expected['id']}")
        profile = observed["encoding"]
        if profile is not None and (
            profile not in PROFILES or expected["evidence"] != "Unknown"
            or (observed["candidate"] or "").lower() != profile or observed["reason"] != "accepted"
        ):
            raise ValueError(f"admission outside its authorized scope for {expected['id']}")
        yield expected, observed


def summarize(documents, document_policy, binaries, binary_policy, policy_name):
    detector, document_corpus, expected_documents, binary_corpus, expected_binaries = EVALUATIONS[policy_name]
    split = documents["split"]
    if documents["corpus"] != document_corpus or split not in ("calibration", "holdout"):
        raise ValueError(f"expected a document split from {document_corpus}")
    if binaries["corpus"] != binary_corpus or binaries["split"] != f"binary-{split}":
        raise ValueError(f"expected the corresponding {binary_corpus} split")
    if len(documents["observations"]) != expected_documents or len(binaries["observations"]) != expected_binaries:
        raise ValueError(f"incomplete document or binary split for {policy_name}")
    exact_sources = {profile: set() for profile in PROFILES}
    admitted = {profile: Counter(exact=0, compatible=0, complete=0, prefix=0) for profile in PROFILES}
    false_admissions = []
    reasons = Counter()
    document_samples = 0
    baseline_exact = 0
    for expected, observed in paired_reports(documents, document_policy, policy_name, detector):
        document_samples += 1
        if expected["source_mapping_agrees"] is not True or "compatible_profiles" not in expected:
            raise ValueError(f"missing valid text reference for {expected['id']}")
        text = expected["expected_class"] == "text"
        baseline_exact += (
            text and expected["suggested_profile"] == expected["exact_profile"]
            and expected["compatible_text"] is True
        )
        reasons[observed["reason"]] += 1
        profile = observed["encoding"]
        if profile is None:
            continue
        compatible = profile in expected["compatible_profiles"]
        admitted[profile]["compatible"] += compatible
        if text and compatible and profile == expected["exact_profile"]:
            admitted[profile]["exact"] += 1
            admitted[profile]["complete" if expected["complete_sample"] else "prefix"] += 1
            exact_sources[profile].add(expected["source_group"])
        else:
            false_admissions.append({"sample": expected["id"], "encoding": profile})

    binary_false_positives = []
    binary_samples = 0
    native_binary_false_positives = 0
    for expected, observed in paired_reports(binaries, binary_policy, policy_name, detector):
        binary_samples += 1
        if expected["expected_class"] != "binary":
            raise ValueError(f"binary comparison contains a different class for {expected['id']}")
        native_binary_false_positives += expected["suggested_profile"] is not None
        if observed["encoding"] is not None:
            binary_false_positives.append({"sample": expected["id"], "encoding": observed["encoding"]})

    for profile, counts in admitted.items():
        counts["exact_source_groups"] = len(exact_sources[profile])
        counts["coverage_gate"] = (
            counts["exact_source_groups"] >= MIN_CORRECT_SOURCE_GROUPS
            and counts["complete"] > 0 and counts["prefix"] > 0
        )
    passes = (
        not false_admissions and not binary_false_positives
        and all(entry["coverage_gate"] for entry in admitted.values())
    )
    return {
        "policy": policy_name,
        "split": split,
        "passes": passes,
        "document_samples": document_samples,
        "binary_samples": binary_samples,
        "baseline_exact": baseline_exact,
        "baseline_binary_false_positives": native_binary_false_positives,
        "admitted_profiles": admitted,
        "false_admissions": false_admissions,
        "binary_false_positives": binary_false_positives,
        "document_policy_outcomes": reasons,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native_documents", type=Path)
    parser.add_argument("policy_documents", type=Path)
    parser.add_argument("native_binary", type=Path)
    parser.add_argument("policy_binary", type=Path)
    parser.add_argument("--policy", choices=EVALUATIONS, default="central-europe-v1")
    args = parser.parse_args()
    paths = (args.native_documents, args.policy_documents, args.native_binary, args.policy_binary)
    result = summarize(*(json.loads(path.read_bytes()) for path in paths), policy_name=args.policy)
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0 if result["passes"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
