#!/usr/bin/env python3
"""Package Developer ID signed macOS tests without requesting notarization."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import sys
import tempfile

import candidate
from sign import digest, write_json


TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
PURPOSE = "manual macOS test"


def signed_test_identity(out):
    binary = out / "hiewbie"
    if binary.is_symlink() or not binary.is_file():
        raise ValueError("Signed test input must be a regular executable")
    signing = json.loads((out / "signing/test-signing.json").read_text())
    if (not isinstance(signing, dict) or
            signing.get("kind") != "developer-id-signed-test" or
            signing.get("notarization_status") != "NotRequested" or
            signing.get("notarization_requested") is not False or
            signing.get("release_qualified") is not False or
            signing.get("hardened_runtime") is not True or
            signing.get("secure_timestamp") is not True or
            signing.get("stapled") is not False or
            signing.get("notarization_id") or
            not isinstance(signing.get("team_id"), str) or
            not re.fullmatch(r"[A-Z0-9]{10}", signing["team_id"])):
        raise ValueError("Expected Developer ID signed test metadata with notarization NotRequested")
    if signing.get("sha256") != digest(binary) or signing.get("size") != binary.stat().st_size:
        raise ValueError("Test executable differs from the signed bytes")
    return signing


def package(target, out):
    if target not in TARGETS:
        raise ValueError("Signed tests require a native macOS target")
    candidate.require_native(target)
    signing = signed_test_identity(out)
    source = json.loads((out / "source.json").read_text())
    if source["commit"] != candidate.commit() or source["target"] != target:
        raise ValueError("Signed test belongs to a different source or target")
    args = ["--target", target, "--artifact", out / "hiewbie", "--commit", source["commit"]]
    inspection = candidate.run(["cargo", "xtask", "inspect", *args])
    (out / "inspection.json").write_text(inspection + "\n")
    evidence = candidate.build_evidence(out, {
        "linker": (out / "linker.txt").read_text().splitlines()[0],
        "sysroot": f'{source["sdk"]}; SDK {source["sdk_version"]}; SDKSettings.json SHA-256 {source["sdk_settings_sha256"]}',
        "xcode": (out / "xcode.txt").read_text().strip(),
        "signing": f'Developer ID team {signing["team_id"]}; notarization NotRequested; test-only',
        "notarization": "NotRequested",
        "purpose": PURPOSE,
        "release_qualified": "false",
    }, ["decode.aarch64", "decode.x86-32"])
    candidate.write_evidence(out, "inspected", evidence)
    candidate.run(["cargo", "xtask", "validate-evidence", *args, "--evidence", out / "inspected.json"], out / "evidence-check.log")
    name = candidate.target_config(target)["artifact_template"].replace("{version}", source["version"])
    archive = out / name
    # The generic packager keeps the full locked dependency notices and exact
    # signed bytes. Ordinary candidate.package still requires Accepted.
    candidate.run(["cargo", "xtask", "package", *args, "--evidence", out / "inspected.json", "--archive", archive], out / "package.log")
    candidate.checksum(archive)
    verify(target, out)


def verify(target, out):
    candidate.require_native(target)
    signing = signed_test_identity(out)
    source = json.loads((out / "source.json").read_text())
    if source["commit"] != candidate.commit() or source["target"] != target:
        raise ValueError("Signed test belongs to a different source or target")
    archives = list(out.glob("*.tar.gz"))
    if len(archives) != 1:
        raise ValueError("Expected exactly one signed test archive")
    archive = archives[0]
    if archive.with_name(archive.name + ".sha256").read_text() != f"{digest(archive)}  {archive.name}\n":
        raise ValueError("Signed test archive checksum differs")
    files = candidate.archive_files(archive)
    metadata = json.loads(files["package.json"][0])
    inputs = metadata["build_inputs"]
    if (inputs.get("notarization") != "NotRequested" or inputs.get("purpose") != PURPOSE or
            inputs.get("release_qualified") != "false"):
        raise ValueError("Archive does not identify a signed test without notarization")
    expected_identity = {
        "target": target, "source_commit": source["commit"],
        "sha256": signing["sha256"], "size": signing["size"],
    }
    if metadata["identity"] != expected_identity:
        raise ValueError("Archive identity differs from the signed test")
    for name, record in metadata["files"].items():
        data, mode = files[name]
        if (len(data) != record["size"] or hashlib.sha256(data).hexdigest() != record["sha256"] or
                mode != record["mode"]):
            raise ValueError(f"Signed test package manifest mismatch: {name}")
    if set(files) != set(metadata["files"]) | {"package.json"}:
        raise ValueError("Signed test package contains unrecorded files")
    payload, mode = files["hiewbie"]
    if (hashlib.sha256(payload).hexdigest() != signing["sha256"] or
            len(payload) != signing["size"] or mode != 0o755):
        raise ValueError("Packaged executable differs from the signed test bytes")
    reports = out / f"runtime-{target}"
    reports.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="hiewbie-signed-test-") as temporary:
        binary = Path(temporary) / "hiewbie"
        binary.write_bytes(payload)
        binary.chmod(0o755)
        candidate.run(["codesign", "--verify", "--strict", "--verbose=2", binary], reports / "codesign.log")
        candidate.run(["codesign", "--display", "--verbose=4", binary], reports / "identity.log")
        identity = (reports / "identity.log").read_text()
        if (f'TeamIdentifier={signing["team_id"]}\n' not in identity or
                "Authority=Developer ID Application:" not in identity or
                "runtime" not in identity or "Timestamp=" not in identity):
            raise ValueError("Packaged executable lacks the expected Developer ID signature")
        arch = "arm64" if target == "aarch64-apple-darwin" else "x86_64"
        candidate.run(["lipo", binary, "-verify_arch", arch], reports / "architecture.log")
        candidate.run([binary, "--help"], reports / "help.log")
        candidate.run([binary, "--version"], reports / "version.log")
        candidate.run([binary, "--capabilities", "--json"], reports / "capabilities.json")
        candidate.run([sys.executable, "-u", candidate.ROOT / "scripts/pty_smoke.py", "--binary", binary], reports / "pty.log")
    write_json(reports / "runtime.json", {
        "source_commit": source["commit"], "target": target, "class": "native",
        "macos_version": platform.mac_ver()[0], "sha256": signing["sha256"],
        "archive_sha256": digest(archive), "help_version_capabilities_pty": "passed",
        "notarization_status": "NotRequested", "notarization_requested": False,
        "minimum_runtime_tested": False, "release_qualified": False,
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["package"])
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    package(args.target, args.out.resolve())


if __name__ == "__main__":
    main()
