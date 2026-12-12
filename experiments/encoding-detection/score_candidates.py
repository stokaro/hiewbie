#!/usr/bin/env python3
"""Score development detector observations through hiewbie's native decoders."""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path


IDENTITY = ("id", "source_group", "sample_sha256", "expected_class", "exact_profile", "complete_sample")
RUST_BACKENDS = {"chardetng-1.0.0", "charset-normalizer-1.1.0"}
RUST_WHATWG = {"big5", "euc-jp", "euc-kr", "iso-2022-jp", "shift-jis"}
PYTHON_COMPARISON = {
    "big5hkscs": "whatwg-big5",
    "euc-jis-2004": "euc-jp",
    "gb18030": "whatwg-gb18030-2022",
    "iso2022-jp-2": "whatwg-iso-2022-jp",
    "shift-jis-2004": "shift-jis",
}


def label_key(label):
    return label.lower().replace("_", "-")


def catalog_key(label):
    return label_key(label).replace("-", "").replace(" ", "")


def map_label(detector, label, catalog):
    """Return a native decoder and whether its name can establish exact identity."""
    key = label_key(label)
    if detector in RUST_BACKENDS:
        if key in RUST_WHATWG:
            return f"whatwg-{key}", detector == "chardetng-1.0.0"
        if key in ("gbk", "gb18030"):
            return "whatwg-gb18030-2022", False
        if key == "ibm866":
            return "cp866", True
    elif key in PYTHON_COMPARISON:
        return PYTHON_COMPARISON[key], False
    return catalog.get(catalog_key(label)), True


def by_id(report):
    rows = {row["id"]: row for row in report["observations"]}
    if len(rows) != len(report["observations"]):
        raise ValueError(f"duplicate sample in {report['detector']}")
    return rows


def score(baseline, candidate):
    detector = candidate["detector"]
    if detector not in RUST_BACKENDS | {"chardet-7.7.0"}:
        raise ValueError(f"unknown label mapping for {detector}")
    if any(baseline[key] != candidate[key] for key in ("corpus", "split")):
        raise ValueError(f"corpus or split differs for {detector}")
    references, suggestions = by_id(baseline), by_id(candidate)
    if references.keys() != suggestions.keys():
        raise ValueError(f"sample coverage differs for {detector}")
    catalog = {
        catalog_key(label): entry["id"]
        for entry in baseline["catalog"]
        for label in [entry["id"], *entry["aliases"]]
    }
    ranked = detector != "chardetng-1.0.0"
    labels = Counter()
    groups = defaultdict(Counter)
    sources = defaultdict(set)
    confusion = defaultdict(Counter)
    recalls = {k: Counter(exact=0, compatible=0) for k in (1, 3)} if ranked else None
    for sample_id, expected in references.items():
        observed = suggestions[sample_id]
        if any(expected[key] != observed[key] for key in IDENTITY):
            raise ValueError(f"sample identity differs for {detector}: {sample_id}")
        kind = expected["expected_class"]
        compatible = expected.get("compatible_profiles")
        verified = expected["source_mapping_agrees"] is True and compatible is not None
        if kind in ("text", "ambiguous") and baseline["split"] != "control" and not verified:
            raise ValueError(f"invalid native reference: {sample_id}")
        rows = observed["ranked"] if ranked else [observed]
        top = rows[0]["encoding"] if rows else None
        mapped, exact_name = map_label(detector, top, catalog) if top else (None, False)
        counts = groups[kind]
        counts["samples"] += 1
        sources[kind].add(expected["source_group"])
        counts["raw_proposals"] += top is not None
        counts["raw_unicode_proposals"] += bool(top and catalog_key(top).startswith("utf"))
        counts["mapped_proposals"] += mapped is not None
        counts["mapped_unicode_proposals"] += bool(mapped and mapped.startswith("utf-"))
        if top and mapped is None:
            labels[top] += 1
        if not verified:
            continue
        counts["referenced_samples"] += 1
        counts["compatible_top1"] += mapped in compatible
        counts["exact_top1"] += exact_name and mapped in compatible and mapped == expected["exact_profile"]
        if kind == "text":
            confusion[expected["exact_profile"]][mapped or ("unmapped" if top else "abstain")] += 1
            if recalls is not None:
                for k, recall in recalls.items():
                    matches = [
                        map_label(detector, label, catalog)
                        for row in rows[:k]
                        for label in [row["encoding"], *row.get("equivalent_encodings", [])]
                        if label
                    ]
                    recall["compatible"] += any(profile in compatible for profile, _ in matches)
                    recall["exact"] += any(
                        exact and profile == expected["exact_profile"] and profile in compatible
                        for profile, exact in matches
                    )

    for kind, counts in groups.items():
        counts["source_groups"] = len(sources[kind])
    return {
        "detector": detector,
        "classes": groups,
        "text_rank_recall": recalls if confusion else None,
        "text_top1_confusion": confusion,
        "unmapped_top1_labels": labels,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native_matrix", type=Path)
    parser.add_argument("candidates", type=Path, nargs="+")
    args = parser.parse_args()
    baseline = json.loads(args.native_matrix.read_bytes())
    print(json.dumps({
        "corpus": baseline["corpus"],
        "split": baseline["split"],
        "candidates": [score(baseline, json.loads(path.read_bytes())) for path in args.candidates],
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
