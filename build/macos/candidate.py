#!/usr/bin/env python3
"""Build and check macOS signing candidates; never publish a GitHub Release."""

import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile

from sign import digest, write_json

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "build"))
from release_evidence import build_evidence, write_evidence


def run(args, log=None):
    print(f"Running {args[0]} {args[1]}", flush=True)
    result = subprocess.run([str(value) for value in args], cwd=ROOT,
                            capture_output=True, text=True, timeout=30 * 60, check=False)
    if log is not None:
        log.write_text(result.stdout + result.stderr)
    if result.returncode:
        detail = f"see {log}" if log is not None else (result.stdout + result.stderr)[-4000:]
        raise RuntimeError(f"{args[0]} {args[1]} failed: {detail}")
    return result.stdout.strip()


def manifest():
    return json.loads((ROOT / "build/targets.json").read_text())


def target_config(target):
    return next(row for row in manifest()["targets"] if row["triple"] == target)


def commit():
    return run(["git", "rev-parse", "HEAD"])


def version():
    metadata = json.loads(run(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
    return next(package["version"] for package in metadata["packages"] if package["name"] == "hiewbie")


def require_native(target):
    expected = "arm64" if target == "aarch64-apple-darwin" else "x86_64"
    if platform.system() != "Darwin" or platform.machine() != expected:
        raise ValueError(f"{target} requires its native macOS runner")


def build(target, out):
    require_native(target)
    out.mkdir(parents=True)
    config = target_config(target)
    run(["rustc", "--version", "--verbose"], out / "rustc.txt")
    run(["xcrun", "clang", "--version"], out / "linker.txt")
    run(["xcodebuild", "-version"], out / "xcode.txt")
    sdk = run(["xcrun", "--show-sdk-path"])
    sdk_version = run(["xcrun", "--show-sdk-version"])
    write_json(out / "source.json", {
        "commit": commit(), "version": version(), "target": target,
        "sdk": sdk, "sdk_version": sdk_version,
        "sdk_settings_sha256": digest(Path(sdk) / "SDKSettings.json"),
        "deployment_target": config["build"]["environment"]["MACOSX_DEPLOYMENT_TARGET"],
    })
    run(["cargo", "fetch", "--locked"], out / "fetch.log")
    run(["cargo", "xtask", "build", "--target", target], out / "build.log")
    shutil.copy2(ROOT / "target" / target / "release/hiewbie", out / "hiewbie")


def signed_identity(out):
    signing = json.loads((out / "signing/signing.json").read_text())
    if (signing["notarization_status"] != "Accepted" or
            signing["sha256"] != digest(out / "hiewbie") or
            signing["size"] != (out / "hiewbie").stat().st_size):
        raise ValueError("Candidate bytes do not match an Accepted notarization")
    return signing


def checksum(archive):
    archive.with_name(archive.name + ".sha256").write_text(f"{digest(archive)}  {archive.name}\n")


def package(target, out):
    require_native(target)
    signing = signed_identity(out)
    source = json.loads((out / "source.json").read_text())
    if source["commit"] != commit() or source["target"] != target:
        raise ValueError("The candidate belongs to a different source or target")
    args = ["--target", target, "--artifact", out / "hiewbie", "--commit", source["commit"]]
    inspection = run(["cargo", "xtask", "inspect", *args])
    (out / "inspection.json").write_text(inspection + "\n")
    evidence = build_evidence(out, {
        "linker": (out / "linker.txt").read_text().splitlines()[0],
        "sysroot": f'{source["sdk"]}; SDK {source["sdk_version"]}; SDKSettings.json SHA-256 {source["sdk_settings_sha256"]}',
        "xcode": (out / "xcode.txt").read_text().strip(),
        "signing": f'Developer ID team {signing["team_id"]}; notarization {signing["notarization_id"]}',
    }, ["decode.aarch64", "decode.x86-32"])
    write_evidence(out, "inspected", evidence)
    run(["cargo", "xtask", "validate-evidence", *args, "--evidence", out / "inspected.json"], out / "evidence-check.log")
    name = target_config(target)["artifact_template"].replace("{version}", source["version"])
    archive = out / name
    run(["cargo", "xtask", "package", *args, "--evidence", out / "inspected.json", "--archive", archive], out / "package.log")
    checksum(archive)
    verify(target, out)


def archive_files(archive):
    """Read our regular-file-only packages without trusting archive paths."""
    stem = archive.name.removesuffix(".tar.gz")
    files = {}
    total = 0
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            path = PurePosixPath(member.name)
            if (not member.isfile() or path.is_absolute() or ".." in path.parts or
                    len(path.parts) < 2 or path.parts[0] != stem):
                raise ValueError("Unexpected archive member")
            name = str(PurePosixPath(*path.parts[1:]))
            total += member.size
            if total > 128 * 1024 * 1024 or name in files:
                raise ValueError("Oversized or duplicate archive member")
            files[name] = (tar.extractfile(member).read(), member.mode)
    return files


def universal_inputs(inputs, out):
    out.mkdir(parents=True)
    supplement = next(row for row in manifest()["supplemental_artifacts"] if row["name"] == "macOS universal CLI")
    binaries = []
    provenance = []
    resources = {}
    source_version = None
    for target in supplement["inputs"]:
        directory = inputs / f"hiewbie-macos-{target}"
        signed = signed_identity(directory)
        source = json.loads((directory / "source.json").read_text())
        if source["commit"] != commit() or source["target"] != target:
            raise ValueError("Universal input has a different commit or target")
        source_version = source_version or source["version"]
        if source["version"] != source_version:
            raise ValueError("Universal input versions differ")
        name = target_config(target)["artifact_template"].replace("{version}", source_version)
        files = archive_files(directory / name)
        if files["hiewbie"][0] != (directory / "hiewbie").read_bytes():
            raise ValueError("Universal input archive differs from the signed executable")
        for name, value in files.items():
            if name in {"hiewbie", "README.txt", "package.json"}:
                continue
            if name == "notices/inventory.json":
                name = f"notices/{target}-inventory.json"
            if name in resources and resources[name] != value:
                raise ValueError(f"Universal input resources disagree: {name}")
            resources[name] = value
        provenance.append({"target": target, "source_commit": source["commit"], "sha256": signed["sha256"]})
        resources[f"inputs/{target}.json"] = ((directory / "inspected.json").read_bytes(), 0o644)
        binaries.append(directory / "hiewbie")
    run(["lipo", "-create", *binaries, "-output", out / "hiewbie"], out / "lipo.log")
    if set(run(["lipo", "-archs", out / "hiewbie"]).split()) != {"arm64", "x86_64"}:
        raise ValueError("Universal executable must contain exactly arm64 and x86_64")
    payload = out / "payload"
    payload.mkdir()
    for name, (data, mode) in resources.items():
        path = payload / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        path.chmod(mode)
    write_json(out / "source.json", {
        "commit": commit(), "version": source_version, "target": "universal-apple-darwin",
        "inputs": provenance, "artifact": supplement["artifact_template"].replace("{version}", source_version),
    })


def universal_package(out):
    signing = signed_identity(out)
    source = json.loads((out / "source.json").read_text())
    if source["commit"] != commit():
        raise ValueError("Universal candidate belongs to another commit")
    payload = out / "payload"
    shutil.copy2(out / "hiewbie", payload / "hiewbie")
    (payload / "README.txt").write_text(
        f'hiewbie {source["version"]} for macOS arm64 and x86_64\n\n'
        "Install: put hiewbie on your PATH. Remove: delete that copy.\n"
        "Run hiewbie --help for usage. Developer ID signed and notarized.\n"
        "Apple does not support stapling a CLI; first-launch ticket lookup may require a network connection.\n"
        "This is a signing candidate. Minimum macOS 11 and the complete release matrix remain unqualified.\n"
    )
    files = {
        str(path.relative_to(payload)): {"sha256": digest(path), "size": path.stat().st_size}
        for path in sorted(payload.rglob("*")) if path.is_file()
    }
    write_json(payload / "package.json", {
        "schema_version": 1, "kind": "macos-universal-signing-candidate",
        "source": source, "signing": signing, "minimum_runtime_verified": False, "files": files,
    })
    archive = out / source["artifact"]
    stem = archive.name.removesuffix(".tar.gz")
    with archive.open("xb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", mtime=0, filename="") as compressed:
        with tarfile.open(fileobj=compressed, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for path in sorted(payload.rglob("*")):
                if path.is_file():
                    relative = str(path.relative_to(payload))
                    data = path.read_bytes()
                    header = tarfile.TarInfo(f"{stem}/{relative}")
                    header.size = len(data)
                    header.mode = 0o755 if relative == "hiewbie" else 0o644
                    tar.addfile(header, io.BytesIO(data))
    checksum(archive)
    shutil.rmtree(payload)


def verify(target, out):
    require_native(target)
    signing = signed_identity(out)
    archives = list(out.glob("*.tar.gz"))
    if len(archives) != 1:
        raise ValueError("Expected exactly one candidate archive")
    archive = archives[0]
    expected_checksum = f"{digest(archive)}  {archive.name}\n"
    if archive.with_name(archive.name + ".sha256").read_text() != expected_checksum:
        raise ValueError("Candidate archive checksum differs")
    files = archive_files(archive)
    metadata = json.loads(files["package.json"][0])
    for name, record in metadata["files"].items():
        data, mode = files[name]
        if len(data) != record["size"] or hashlib.sha256(data).hexdigest() != record["sha256"]:
            raise ValueError(f"Candidate package manifest mismatch: {name}")
        if "mode" in record and mode != record["mode"]:
            raise ValueError(f"Candidate package mode mismatch: {name}")
    if set(files) != set(metadata["files"]) | {"package.json"}:
        raise ValueError("Candidate package contains unrecorded files")
    reports = out / f"runtime-{target}"
    reports.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="hiewbie-candidate-") as temporary:
        binary = Path(temporary) / "hiewbie"
        binary.write_bytes(files["hiewbie"][0])
        binary.chmod(0o755)
        if digest(binary) != signing["sha256"]:
            raise ValueError("Packaged executable differs from notarized bytes")
        run(["codesign", "--verify", "--strict", "--verbose=2", binary], reports / "codesign.log")
        arch = "arm64" if target == "aarch64-apple-darwin" else "x86_64"
        run(["lipo", "-verify_arch", arch, binary], reports / "architecture.log")
        run([binary, "--help"], reports / "help.log")
        run([binary, "--version"], reports / "version.log")
        run([binary, "--capabilities", "--json"], reports / "capabilities.json")
        run([sys.executable, "-u", ROOT / "scripts/pty_smoke.py", "--binary", binary], reports / "pty.log")
    write_json(reports / "runtime.json", {
        "source_commit": commit(), "target": target, "class": "native",
        "macos_version": platform.mac_ver()[0], "sha256": signing["sha256"],
        "archive_sha256": digest(archive), "help_version_capabilities_pty": "passed",
        "minimum_runtime_tested": False,
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["build", "package", "universal-inputs", "universal-package", "verify"])
    parser.add_argument("--target")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--inputs", type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    if args.operation == "universal-inputs":
        universal_inputs(args.inputs.resolve(), out)
    elif args.operation == "universal-package":
        universal_package(out)
    else:
        {"build": build, "package": package, "verify": verify}[args.operation](args.target, out)


if __name__ == "__main__":
    main()
