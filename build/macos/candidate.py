#!/usr/bin/env python3
"""Build and check macOS signing candidates; never publish a GitHub Release."""

import argparse
import ctypes
import errno
import gzip
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

from sign import digest, write_json

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "build"))
from release_evidence import build_evidence, write_evidence


NATIVE_ARCHITECTURES = {"aarch64-apple-darwin": "arm64", "x86_64-apple-darwin": "x86_64"}


# A release build takes up to half an hour on the Intel runners.
BUILD_SECONDS = 60 * 60


def run(args, log=None, *, cwd=ROOT, timeout=30 * 60, env=None):
    print(f"Running {args[0]} {args[1]}", flush=True)
    result = subprocess.run([str(value) for value in args], cwd=cwd,
                            capture_output=True, text=True, timeout=timeout, check=False,
                            env=None if env is None else {**os.environ, **env})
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
    expected = NATIVE_ARCHITECTURES[target]
    if platform.system() != "Darwin" or platform.machine() != expected:
        raise ValueError(f"{target} requires its native macOS runner")
    if expected == "x86_64" and under_rosetta():
        raise ValueError("An Intel macOS test must run without Rosetta translation")


def sysctlbyname():
    # Query the verifier itself. An external sysctl process can use a different architecture.
    function = ctypes.CDLL(None, use_errno=True).sysctlbyname
    function.argtypes = [ctypes.c_char_p, ctypes.c_void_p, ctypes.POINTER(ctypes.c_size_t),
                         ctypes.c_void_p, ctypes.c_size_t]
    function.restype = ctypes.c_int
    return function


def sysctl_flag(name, meaning):
    """A 0 or 1 sysctl; None when the kernel does not define it."""
    value = ctypes.c_int()
    size = ctypes.c_size_t(ctypes.sizeof(value))
    if sysctlbyname()(name, ctypes.byref(value), ctypes.byref(size), None, 0) != 0:
        error = ctypes.get_errno()
        if error == errno.ENOENT:
            return None
        raise OSError(error, f"Could not determine {meaning}")
    if size.value != ctypes.sizeof(value) or value.value not in (0, 1):
        raise ValueError(f"Unexpected {meaning} status")
    return value.value == 1


def under_rosetta():
    return sysctl_flag(b"sysctl.proc_translated", "whether the verifier is translated") is True


def cpu_name():
    value = ctypes.create_string_buffer(256)
    size = ctypes.c_size_t(len(value))
    if sysctlbyname()(b"machdep.cpu.brand_string", value, ctypes.byref(size), None, 0) != 0:
        raise OSError(ctypes.get_errno(), "Could not read the CPU name")
    return value.value.decode("utf-8", "replace").strip()


def host():
    """The runtime class of this Mac and its CPU name.

    GitHub's hosted macOS runners are virtual machines. The kernel reports a
    hypervisor in kern.hv_vmm_present, which macOS 11 and later define.
    """
    hypervisor = sysctl_flag(b"kern.hv_vmm_present", "whether a hypervisor runs this Mac")
    if hypervisor is None:
        raise ValueError("This macOS does not report whether it runs under a hypervisor")
    return ("virtual-machine" if hypervisor else "native"), cpu_name()


def minimum_macos_version(target, actual):
    # Since macOS 11 the major number names the release; minor numbers are its updates.
    expected = target_config(target)["runtime"]["minimum_versions"]["os"]
    major = expected.split(".")[0]
    if not re.fullmatch(re.escape(major) + r"(?:\.[0-9]+)*", actual):
        raise ValueError(f"Minimum-runtime verification requires macOS {major}. Found {actual or 'unknown'}")
    return expected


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
    # The program names its commit.
    run(["cargo", "xtask", "build", "--target", target], out / "build.log", timeout=BUILD_SECONDS,
        env={"HIEWBIE_COMMIT": commit()})
    shutil.copy2(ROOT / "target" / target / "release/hiewbie", out / "hiewbie")
    shutil.copy2(ROOT / "target" / target / "release/hiewbie-hem-portable-host",
                 out / "hiewbie-hem-portable-host")


def signed_identity(out, binary="hiewbie", reports="signing"):
    signing = json.loads((out / reports / "signing.json").read_text())
    path = out / binary
    if (signing["notarization_status"] != "Accepted" or
            signing["sha256"] != digest(path) or
            signing["size"] != path.stat().st_size):
        raise ValueError("Candidate bytes do not match an Accepted notarization")
    return signing


def checksum(archive):
    archive.with_name(archive.name + ".sha256").write_text(f"{digest(archive)}  {archive.name}\n")


def package(target, out, *, minimum_runtime=False):
    require_native(target)
    signing = signed_identity(out)
    helper_signing = signed_identity(out, "hiewbie-hem-portable-host", "helper-signing")
    signing_note = (f'Developer ID team {signing["team_id"]}; editor notarization '
                    f'{signing["notarization_id"]}; portable helper notarization '
                    f'{helper_signing["notarization_id"]}')
    archive = package_inspected(target, out, signing_note)
    checksum(archive)
    verify(target, out, minimum_runtime=minimum_runtime)


def package_inspected(target, out, signing_note):
    """Produce the thin archive. Only package() qualifies a signed candidate."""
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
        "signing": signing_note,
    }, ["decode.aarch64", "decode.x86-32"])
    write_evidence(out, "inspected", evidence)
    run(["cargo", "xtask", "validate-evidence", *args, "--evidence", out / "inspected.json"], out / "evidence-check.log")
    name = target_config(target)["artifact_template"].replace("{version}", source["version"])
    archive = out / name
    run(["cargo", "xtask", "package", *args, "--evidence", out / "inspected.json",
         "--archive", archive, "--helper", out / "hiewbie-hem-portable-host"],
        out / "package.log")
    return archive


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


def thin_slice(universal, target, output):
    run(["lipo", universal, "-thin", NATIVE_ARCHITECTURES[target], "-output", output])
    return output


def unsigned_digest(binary, scratch):
    """Digest of a Mach-O file without its code signature.

    Signing the universal file rewrites each slice's signature, so a signed
    slice can only be matched with its tested input after both signatures are
    removed.
    """
    copy = scratch / f"{binary.name}.unsigned"
    shutil.copyfile(binary, copy)
    run(["codesign", "--remove-signature", copy])
    return digest(copy)


def inspect_slice(binary, target, revision):
    inspection = json.loads(run(["cargo", "xtask", "inspect", "--target", target,
                                 "--artifact", binary, "--commit", revision]))
    if (inspection["status"] != "complete" or
            inspection["identity"] != {"target": target, "source_commit": revision,
                                       "sha256": digest(binary), "size": binary.stat().st_size}):
        raise ValueError(f"The universal {target} slice did not pass inspection")
    return inspection


def record_input_slices(universal, provenance, binaries, unsigned_key):
    """Require each unsigned universal slice to be its tested input, byte for byte."""
    with tempfile.TemporaryDirectory(prefix="hiewbie-slices-") as temporary:
        scratch = Path(temporary)
        for item, binary in zip(provenance, binaries, strict=True):
            target = item["target"]
            if thin_slice(universal, target, scratch / target).read_bytes() != binary.read_bytes():
                raise ValueError(f"The universal {target} slice differs from its tested input")
            item[unsigned_key] = unsigned_digest(binary, scratch)


def check_signed_slices(universal, source, reports, *, unsigned_key, slice_key,
                        inspection_key, report_prefix):
    """Match each signed slice with its tested input and inspect it as that target."""
    reports.mkdir()
    with tempfile.TemporaryDirectory(prefix="hiewbie-slices-") as temporary:
        scratch = Path(temporary)
        for item in source["inputs"]:
            target = item["target"]
            binary = thin_slice(universal, target, scratch / target)
            if unsigned_digest(binary, scratch) != item[unsigned_key]:
                raise ValueError(f"The signed universal {target} slice does not match its tested input")
            inspection = inspect_slice(binary, target, source["commit"])
            write_json(reports / f"{report_prefix}{target}-inspection.json", inspection)
            item[slice_key] = inspection["identity"]["sha256"]
            item[inspection_key] = inspection["status"]


def universal_inputs(inputs, out):
    out.mkdir(parents=True)
    supplement = next(row for row in manifest()["supplemental_artifacts"] if row["name"] == "macOS universal CLI")
    binaries = []
    helper_binaries = []
    provenance = []
    resources = {}
    source_version = None
    for target in supplement["inputs"]:
        directory = inputs / f"hiewbie-macos-{target}"
        signed = signed_identity(directory)
        helper_signed = signed_identity(
            directory, "hiewbie-hem-portable-host", "helper-signing"
        )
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
        if (files["hiewbie-hem-portable-host"][0] !=
                (directory / "hiewbie-hem-portable-host").read_bytes()):
            raise ValueError("Universal input archive differs from the signed portable helper")
        for name, value in files.items():
            if name in {"hiewbie", "hiewbie-hem-portable-host", "README.txt", "package.json"}:
                continue
            if name == "notices/inventory.json":
                name = f"notices/{target}-inventory.json"
            if name in resources and resources[name] != value:
                raise ValueError(f"Universal input resources disagree: {name}")
            resources[name] = value
        provenance.append({
            "target": target,
            "source_commit": source["commit"],
            "sha256": signed["sha256"],
            "helper_sha256": helper_signed["sha256"],
        })
        resources[f"inputs/{target}.json"] = ((directory / "inspected.json").read_bytes(), 0o644)
        binaries.append(directory / "hiewbie")
        helper_binaries.append(directory / "hiewbie-hem-portable-host")
    run(["lipo", "-create", *binaries, "-output", out / "hiewbie"], out / "lipo.log")
    if set(run(["lipo", "-archs", out / "hiewbie"]).split()) != {"arm64", "x86_64"}:
        raise ValueError("Universal executable must contain exactly arm64 and x86_64")
    record_input_slices(out / "hiewbie", provenance, binaries, "unsigned_sha256")
    run(["lipo", "-create", *helper_binaries,
         "-output", out / "hiewbie-hem-portable-host"], out / "helper-lipo.log")
    if set(run(["lipo", "-archs", out / "hiewbie-hem-portable-host"]).split()) != {
            "arm64", "x86_64"}:
        raise ValueError("Universal helper must contain exactly arm64 and x86_64")
    record_input_slices(
        out / "hiewbie-hem-portable-host", provenance, helper_binaries,
        "helper_unsigned_sha256"
    )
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
    helper_signing = signed_identity(out, "hiewbie-hem-portable-host", "helper-signing")
    source = json.loads((out / "source.json").read_text())
    if source["commit"] != commit():
        raise ValueError("Universal candidate belongs to another commit")
    check_signed_slices(
        out / "hiewbie", source, out / "slices", unsigned_key="unsigned_sha256",
        slice_key="slice_sha256", inspection_key="slice_inspection", report_prefix=""
    )
    check_signed_slices(
        out / "hiewbie-hem-portable-host", source, out / "helper-slices",
        unsigned_key="helper_unsigned_sha256", slice_key="helper_slice_sha256",
        inspection_key="helper_slice_inspection", report_prefix="helper-"
    )
    write_json(out / "source.json", source)
    payload = out / "payload"
    shutil.copy2(out / "hiewbie", payload / "hiewbie")
    shutil.copy2(out / "hiewbie-hem-portable-host", payload / "hiewbie-hem-portable-host")
    (payload / "README.txt").write_text(
        f'hiewbie {source["version"]} for macOS arm64 and x86_64\n\n'
        "Install: keep hiewbie-hem-portable-host next to hiewbie and put hiewbie on your PATH. "
        "Remove: delete both copies.\n"
        "Run hiewbie --help for usage. Developer ID signed and notarized.\n"
        "Apple does not support stapling a CLI; first-launch ticket lookup may require a network connection.\n"
        "Requires macOS 15 or later.\n"
        "Compare the archive with SHA256SUMS of its release at\n"
        "https://github.com/stokaro/hiewbie/releases\n"
        f'Source commit: {source["commit"]}\n'
    )
    files = {
        str(path.relative_to(payload)): {"sha256": digest(path), "size": path.stat().st_size}
        for path in sorted(payload.rglob("*")) if path.is_file()
    }
    write_json(payload / "package.json", {
        "schema_version": 1, "kind": "macos-universal-signing-candidate",
        "source": source, "signing": signing, "helper_signing": helper_signing,
        "minimum_runtime_verified": False, "files": files,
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
                    header.mode = 0o755 if relative in {
                        "hiewbie", "hiewbie-hem-portable-host"
                    } else 0o644
                    tar.addfile(header, io.BytesIO(data))
    checksum(archive)
    shutil.rmtree(payload)


def exercise_cli(target, binary, helper_binary, reports, scratch, *, checkout=ROOT):
    """Check the signatures and architecture before running the packaged programs."""
    run(["codesign", "--verify", "--strict", "--verbose=2", binary], reports / "codesign.log")
    run(["codesign", "--verify", "--strict", "--verbose=2", helper_binary],
        reports / "helper-codesign.log")
    arch = NATIVE_ARCHITECTURES[target]
    run(["lipo", binary, "-verify_arch", arch], reports / "architecture.log")
    run(["lipo", helper_binary, "-verify_arch", arch], reports / "helper-architecture.log")
    run([binary, "--help"], reports / "help.log")
    run([binary, "--version"], reports / "version.log")
    capabilities = json.loads(
        run([binary, "--capabilities", "--json"], reports / "capabilities.json")
    )
    hem = next(
        row for row in capabilities["capabilities"] if row["id"] == "extensions.hem"
    )
    if (hem["status"] != "limited" or
            hem.get("backend", {}).get("name") != "hiewbie-hem-portable-host"):
        raise ValueError("Packaged editor did not select the packaged portable HEM helper")
    fixtures = scratch / "host-inspection"
    run([sys.executable, checkout / "build/host_inspection.py", fixtures])
    run(["/bin/sh", fixtures / "host-inspection.sh", binary], reports / "host-inspection.log")
    run([sys.executable, "-u", checkout / "scripts/pty_smoke.py", "--binary", binary], reports / "pty.log")


def verify(target, out, *, minimum_runtime=False):
    require_native(target)
    macos_version = platform.mac_ver()[0]
    minimum_version = minimum_macos_version(target, macos_version) if minimum_runtime else None
    signing = signed_identity(out)
    helper_signing = signed_identity(out, "hiewbie-hem-portable-host", "helper-signing")
    archives = list(out.glob("*.tar.gz"))
    if len(archives) != 1:
        raise ValueError("Expected exactly one candidate archive")
    archive = archives[0]
    archive_digest = digest(archive)
    expected_checksum = f"{archive_digest}  {archive.name}\n"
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
    executable, _ = files["hiewbie"]
    if hashlib.sha256(executable).hexdigest() != signing["sha256"]:
        raise ValueError("Packaged executable differs from notarized bytes")
    helper, _ = files["hiewbie-hem-portable-host"]
    if hashlib.sha256(helper).hexdigest() != helper_signing["sha256"]:
        raise ValueError("Packaged portable helper differs from notarized bytes")
    revision = commit()
    identity = {"target": target, "source_commit": revision,
                "sha256": signing["sha256"], "size": len(executable)}
    inspection = None
    universal_input = None
    if metadata.get("kind") == "macos-universal-signing-candidate":
        universal = metadata["source"]
        inputs = {item["target"]: item for item in universal["inputs"]}
        universal_input = inputs.get(target)
        if universal["commit"] != revision or (universal_input or {}).get("source_commit") != revision:
            raise ValueError("Universal archive does not match the checkout and selected target")
    elif metadata.get("identity") != identity:
        raise ValueError("Candidate archive does not match the checkout, target, or executable")
    elif minimum_runtime:
        inspection = json.loads((out / "inspected.json").read_text())
        if (inspection["identity"] != identity or inspection["state"] != "inspected" or
                metadata["baseline_id"] != target_config(target)["runtime"]["id"] or
                inspection["inspection"]["baseline_id"] != metadata["baseline_id"]):
            raise ValueError("Candidate inspection evidence does not match the archive or baseline")

    variant = "-minimum" if minimum_runtime else ""
    reports = out / f"runtime-{target}{variant}"
    reports.mkdir(exist_ok=True)
    runtime_class, cpu = host()
    (reports / "host.txt").write_text(f"class: {runtime_class}\ncpu: {cpu}\nmacos: {macos_version}\n")
    with tempfile.TemporaryDirectory(prefix="hiewbie-candidate-") as temporary:
        binary = Path(temporary) / "hiewbie"
        binary.write_bytes(executable)
        binary.chmod(0o755)
        helper_binary = Path(temporary) / "hiewbie-hem-portable-host"
        helper_binary.write_bytes(helper)
        helper_binary.chmod(0o755)
        if universal_input is not None:
            scratch = Path(temporary)
            native_slice = thin_slice(binary, target, scratch / "native-slice")
            if (digest(native_slice) != universal_input.get("slice_sha256") or
                    unsigned_digest(native_slice, scratch) != universal_input.get("unsigned_sha256")):
                raise ValueError(f"The universal {target} slice does not match its tested input")
            helper_slice = thin_slice(helper_binary, target, scratch / "helper-native-slice")
            if (digest(helper_slice) != universal_input.get("helper_slice_sha256") or
                    unsigned_digest(helper_slice, scratch) !=
                    universal_input.get("helper_unsigned_sha256")):
                raise ValueError(
                    f"The universal helper {target} slice does not match its tested input"
                )
        exercise_cli(target, binary, helper_binary, reports, Path(temporary))
    if digest(archive) != archive_digest:
        raise ValueError("Candidate archive changed during the runtime replay")
    write_json(reports / "runtime.json", {
        "source_commit": revision, "target": target, "class": runtime_class,
        "macos_version": macos_version, "sha256": signing["sha256"],
        "helper_sha256": helper_signing["sha256"],
        "archive_sha256": archive_digest, "help_version_capabilities_pty": "passed",
        "host_inspection": "passed",
        "minimum_runtime_tested": minimum_runtime,
    })
    if inspection is not None:
        # The target schema covers thin artifacts. Universal evidence stays in runtime.json.
        baseline = target_config(target)["runtime"]
        inspection["state"] = "runtime-verified"
        inspection["runtime"] = {
            "identity": identity,
            "baseline_id": baseline["id"],
            "environment": {
                "class": runtime_class, "system": "macos", "machine": baseline["machine"],
                "versions": {"os": macos_version}, "features": [],
                "description": (f"macOS {macos_version} on {cpu}, "
                                f"{'a virtual machine' if runtime_class == 'virtual-machine' else 'bare metal'}, "
                                f"at the selected {minimum_version} baseline"),
            },
            "checks": baseline["runtime_checks"], "verified_capabilities": [],
            "minimum_runtime_tested": True, "log_ref": "pty.log", "passed": True,
        }
        write_evidence(reports, "runtime-verified", inspection)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["build", "package", "universal-inputs", "universal-package", "verify"])
    parser.add_argument("--target", choices=NATIVE_ARCHITECTURES)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--inputs", type=Path)
    parser.add_argument("--minimum-runtime", action="store_true", help="Require the configured macOS floor")
    args = parser.parse_args()
    if args.minimum_runtime and args.operation not in ("package", "verify"):
        parser.error("--minimum-runtime requires package or verify")
    if args.operation in ("build", "package", "verify") and not args.target:
        parser.error(f"{args.operation} requires --target")
    out = args.out.resolve()
    if args.operation == "universal-inputs":
        universal_inputs(args.inputs.resolve(), out)
    elif args.operation == "universal-package":
        universal_package(out)
    elif args.operation == "verify":
        verify(args.target, out, minimum_runtime=args.minimum_runtime)
    elif args.operation == "package":
        package(args.target, out, minimum_runtime=args.minimum_runtime)
    else:
        build(args.target, out)


if __name__ == "__main__":
    main()
