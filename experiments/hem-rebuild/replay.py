#!/usr/bin/env python3
"""Rebuild the pinned XorBlock source and exercise the native HEM probe."""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]
ARCHIVE_SHA256 = "de07497910d3cac2687b15864392369928095608c21bba1d09c53f271ae3bced"
SOURCE_SHA256 = "2745669771e42b5685d9c407aed2f925d099336782e7861be9e362a134d06a0e"
EXPECTED_CHECKS = [
    "Passed: review and Undo/Redo",
    "Passed: read and preserve a pending edit through Undo",
    "Passed: canceled prompt",
    "Passed: read-only document",
    "Passed: no-op mask",
]


def compile_module(source: bytes, cc: str, work: Path) -> tuple[Path, dict]:
    system = platform.system()
    header = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory(prefix="hem-source-", dir=work) as temp:
        build = Path(temp)
        input_path = build / "xorblock.c"
        input_path.write_bytes(source)
        if system == "Windows":
            library = work / "xorblock.dll"
            flags = ["/nologo", "/std:c11", "/O2", "/W3", "/WX", "/MT", "/LD", "/Bv"]
            command = [cc, *flags, f"/I{header}", str(input_path), f"/Fe{library}"]
        else:
            extension, link = ("dylib", "-dynamiclib") if system == "Darwin" else ("so", "-shared")
            library = work / f"xorblock.{extension}"
            flags = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-fPIC", link]
            command = [cc, *flags, "-I", str(header), str(input_path), "-o", str(library)]
        result = subprocess.run(
            command, cwd=build, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, errors="replace", timeout=60, check=False,
        )
        if result.returncode:
            raise SystemExit(result.stdout)
        if system == "Windows":
            compiler = f"MSVC {os.environ['VCToolsVersion']}"
        else:
            compiler = subprocess.check_output(
                [cc, "--version"], text=True, timeout=5,
            ).splitlines()[0]
    return library, {
        "schema_version": 1,
        "module": "XorBlock 1.00",
        "qualification": "compile-only",
        "builder": platform.platform(),
        "builder_machine": platform.machine(),
        "compiler": compiler,
        "compiler_flags": flags,
        "archive_sha256": ARCHIVE_SHA256,
        "source_sha256": SOURCE_SHA256,
        "compatibility_header_sha256": hashlib.sha256((header / "hem.h").read_bytes()).hexdigest(),
        "replay_script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "native_library_sha256": hashlib.sha256(library.read_bytes()).hexdigest(),
    }


def verified_checks(output: str) -> list[str]:
    checks = [line.strip() for line in output.splitlines() if line.startswith("Passed: ")]
    if checks != EXPECTED_CHECKS:
        raise SystemExit(f"The probe did not report all expected checks: {checks!r}")
    return checks


def run_module(probe: Path, library: Path, runner: str | None) -> dict:
    probe = probe.resolve(strict=True)
    command = [runner, probe] if runner else [probe]
    refused = subprocess.run(
        [*command, library], capture_output=True, text=True, timeout=30,
    )
    if not refused.returncode or "Usage:" not in refused.stderr:
        raise SystemExit(f"The probe did not require a native execution grant.\n{refused.stderr}")
    replay = subprocess.run(
        [*command, "--allow-native-execution", library], check=True, timeout=30,
        text=True, stdout=subprocess.PIPE,
    )
    return {
        "qualification": "probe-replay",
        "execution": "qemu-user" if runner else "native",
        "probe_sha256": hashlib.sha256(probe.read_bytes()).hexdigest(),
        "grant_required": True,
        "checks": verified_checks(replay.stdout),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--allow-native-execution", action="store_true")
    parser.add_argument("--cc", default="cl.exe" if os.name == "nt" else "cc")
    parser.add_argument("--build-only", metavar="DIRECTORY", type=Path)
    parser.add_argument("--keep-library", metavar="DIRECTORY", type=Path,
                        help="copy the successfully replayed library to a local directory")
    parser.add_argument("--runner", help="Target execution command, e.g. qemu-riscv64")
    parser.add_argument("archive", type=Path)
    parser.add_argument("probe", type=Path, nargs="?")
    options = parser.parse_args()
    if (options.build_only is None) == (options.probe is None):
        parser.error("Provide either --build-only DIRECTORY or a probe executable.")
    if options.probe and not options.allow_native_execution:
        parser.error("Running a probe requires --allow-native-execution.")
    if options.build_only and (options.runner or options.keep_library):
        parser.error("--runner and --keep-library require a probe executable.")

    archive_bytes = options.archive.read_bytes()
    if hashlib.sha256(archive_bytes).hexdigest() != ARCHIVE_SHA256:
        raise SystemExit("XorBlock.zip differs from the qualified archive.")
    with zipfile.ZipFile(io.BytesIO(archive_bytes)) as archive:
        source = archive.read("Src/xorblock.c")
    if hashlib.sha256(source).hexdigest() != SOURCE_SHA256:
        raise SystemExit("Src/xorblock.c differs from the qualified source.")

    if options.build_only:
        work = options.build_only.resolve()
        work.mkdir(parents=True, exist_ok=True)
        _, evidence = compile_module(source, options.cc, work)
    else:
        build = ROOT / "target"
        build.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="hem-rebuild-", dir=build) as temp:
            library, evidence = compile_module(source, options.cc, Path(temp))
            evidence.update(run_module(options.probe, library, options.runner))
            if options.keep_library:
                options.keep_library.mkdir(parents=True, exist_ok=True)
                destination = options.keep_library / library.name
                try:
                    with destination.open("xb") as output:
                        output.write(library.read_bytes())
                except FileExistsError:
                    raise SystemExit(f"Use a new output directory: {destination} already exists.") from None
    print(json.dumps(evidence, indent=2))


if __name__ == "__main__":
    main()
