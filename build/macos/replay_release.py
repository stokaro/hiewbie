#!/usr/bin/env python3
"""Exercise a verified universal release on an additional native Mac."""

import argparse
import json
from pathlib import Path
import platform
import re
import shutil
import tempfile

import candidate
from sign import digest, write_json


EDITOR = "hiewbie"
HELPER = "hiewbie-hem-portable-host"


def exactly_one(rows, description):
    if len(rows) != 1:
        raise ValueError(f"Expected one {description}, found {len(rows)}")
    return rows[0]


def read_package(assets, record, scratch):
    """Use only the bytes checked by verify-release, even after it returns."""
    name = record["name"]
    path = assets / name
    if (path.name != name or path.is_symlink() or not path.is_file()
            or path.stat().st_size != record["size"]):
        raise ValueError(f"Package differs from the verified release: {name}")
    # Extract the private copy we checked, even if the download is replaced.
    archive = scratch / name
    shutil.copyfile(path, archive)
    if digest(archive) != record["sha256"]:
        raise ValueError(f"Package differs from the verified release: {name}")
    files = candidate.archive_files(archive)
    for member in (EDITOR, HELPER):
        if member not in files or files[member][1] != 0o755:
            raise ValueError(f"Missing packaged executable or incorrect mode: {member}")
    return files


def match_input(target, scratch, name, thin, universal, source, signing):
    """Compare the two signed inputs with the same Apple tools on this Mac."""
    prefix = "helper_" if name == HELPER else ""
    if source[prefix + "slice_inspection"] != "complete":
        raise ValueError(f"Incomplete {target} slice inspection for {name}")
    if not re.fullmatch(r"[a-f0-9]{64}", source[prefix + "unsigned_sha256"]):
        raise ValueError(f"Invalid signing host digest for {name}")
    original = scratch / ("tested-" + name)
    original.write_bytes(thin[name][0])
    binary = scratch / name
    binary.write_bytes(universal[name][0])
    binary.chmod(0o755)
    if digest(original) != source[prefix + "sha256"]:
        raise ValueError(f"Wrong {target} input for {name}")
    if (signing["notarization_status"] != "Accepted" or signing["sha256"] != digest(binary)
            or signing["size"] != binary.stat().st_size):
        raise ValueError(f"Universal {name} differs from the notarized program")
    candidate.run(["codesign", "--verify", "--strict", "--verbose=2", original])
    part = candidate.thin_slice(binary, target, scratch / ("slice-" + name))
    if digest(part) != source[prefix + "slice_sha256"]:
        raise ValueError(f"Wrong {target} signed slice for {name}")
    # Signing the universal package replaces the signature on each slice.
    # Compare complete temporary copies after removing each signature locally.
    # The signing and minimum-runtime jobs retain their own digest checks.
    if candidate.unsigned_digest(original, scratch) != candidate.unsigned_digest(part, scratch):
        raise ValueError(f"Universal {target} slice differs from the tested {name}")
    return binary


def replay(target, assets, evidence, out, *, checkout=candidate.ROOT):
    """Require the completed release gate before any supplemental execution."""
    candidate.require_native(target)
    if any(out == path or path in out.parents for path in (assets, evidence)):
        raise ValueError("Choose a new report directory outside the release inputs")
    revision = candidate.run(["git", "rev-parse", "HEAD"], cwd=checkout)
    report = json.loads(candidate.run([
        "cargo", "xtask", "verify-release", "--commit", revision,
        "--assets", assets, "--evidence", evidence,
    ], cwd=checkout))
    if report["commit"] != revision:
        raise ValueError("Release report belongs to another commit")
    thin_record = exactly_one(
        [row for row in report["assets"] if row["verified"].get("target") == target],
        f"native {target} package",
    )
    universal_record = exactly_one(
        [row for row in report["assets"] if row["verified"]["kind"] == "universal"],
        "universal package",
    )
    runtime_class, _ = candidate.host()
    with tempfile.TemporaryDirectory(prefix="hiewbie-replay-") as directory:
        scratch = Path(directory)
        thin = read_package(assets, thin_record, scratch)
        universal = read_package(assets, universal_record, scratch)
        metadata = json.loads(universal["package.json"][0])
        source = metadata["source"]
        item = exactly_one(
            [row for row in source["inputs"] if row["target"] == target],
            f"tested {target} input",
        )
        if (source["commit"] != revision or item["source_commit"] != revision
                or source["version"] != report["version"]):
            raise ValueError(f"Universal {target} input has a different commit or version")
        out.mkdir(parents=True)
        editor = match_input(target, scratch, EDITOR, thin, universal, item, metadata["signing"])
        helper = match_input(target, scratch, HELPER, thin, universal, item, metadata["helper_signing"])
        candidate.exercise_cli(target, editor, helper, out, scratch, checkout=checkout)
        if (digest(editor) != universal_record["verified"]["executable_sha256"]
                or digest(helper) != metadata["helper_signing"]["sha256"]):
            raise ValueError("A packaged program changed during replay")
        for record in (thin_record, universal_record):
            if digest(assets / record["name"]) != record["sha256"]:
                raise ValueError(f"Package changed during replay: {record['name']}")
        write_json(out / "supplemental.json", {
            "source_commit": revision, "target": target, "version": report["version"],
            "class": runtime_class, "macos_version": platform.mac_ver()[0],
            "archive_sha256": universal_record["sha256"], "thin_archive_sha256": thin_record["sha256"],
            "sha256": digest(editor), "helper_sha256": digest(helper),
            "same_host_comparison": "passed", "help_version_capabilities_pty": "passed",
            "host_inspection": "passed", "minimum_runtime_tested": False,
        })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=candidate.NATIVE_ARCHITECTURES, required=True)
    parser.add_argument("--checkout", type=Path, default=candidate.ROOT,
                        help="clean source checkout of the candidate commit")
    parser.add_argument("--assets", required=True, type=Path)
    parser.add_argument("--evidence", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path, help="new directory outside the package set")
    args = parser.parse_args()
    replay(args.target, args.assets.resolve(), args.evidence.resolve(), args.out.resolve(),
           checkout=args.checkout.resolve())
    print(f"Passed supplemental {args.target} replay. See {args.out / 'supplemental.json'}")


if __name__ == "__main__":
    main()
