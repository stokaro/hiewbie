#!/usr/bin/env python3
"""Rebuild the pinned XorBlock source and exercise the native HEM probe."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]
ARCHIVE_SHA256 = "de07497910d3cac2687b15864392369928095608c21bba1d09c53f271ae3bced"
SOURCE_SHA256 = "2745669771e42b5685d9c407aed2f925d099336782e7861be9e362a134d06a0e"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--allow-native-execution", action="store_true", required=True)
    parser.add_argument("--cc", default="cc")
    parser.add_argument("archive", type=Path)
    parser.add_argument("probe", type=Path)
    options = parser.parse_args()

    with options.archive.open("rb") as stream:
        archive_digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if archive_digest != ARCHIVE_SHA256:
        raise SystemExit("XorBlock.zip differs from the qualified archive.")
    with zipfile.ZipFile(options.archive) as archive:
        source = archive.read("Src/xorblock.c")
    if hashlib.sha256(source).hexdigest() != SOURCE_SHA256:
        raise SystemExit("Src/xorblock.c differs from the qualified source.")

    build = ROOT / "target"
    build.mkdir(exist_ok=True)
    system = platform.system()
    link = "-dynamiclib" if system == "Darwin" else "-shared"
    extension = "dylib" if system == "Darwin" else "so"
    header = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory(prefix="hem-rebuild-", dir=build) as temp:
        work = Path(temp)
        input_path = work / "xorblock.c"
        library = work / f"xorblock.{extension}"
        input_path.write_bytes(source)
        flags = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-fPIC", link]
        subprocess.run(
            [options.cc, *flags, "-I", header, input_path, "-o", library],
            check=True,
            timeout=30,
        )
        replay = subprocess.run(
            [options.probe.resolve(strict=True), "--allow-native-execution", library],
            check=True,
            timeout=20,
            text=True,
            stdout=subprocess.PIPE,
        )
        compiler = subprocess.check_output(
            [options.cc, "--version"], text=True, timeout=5
        ).splitlines()[0]
        evidence = {
            "system": platform.platform(),
            "machine": platform.machine(),
            "compiler": compiler,
            "compiler_flags": flags,
            "archive_sha256": ARCHIVE_SHA256,
            "source_sha256": SOURCE_SHA256,
            "native_library_sha256": hashlib.sha256(library.read_bytes()).hexdigest(),
            "checks": replay.stdout.splitlines(),
        }
    print(json.dumps(evidence, indent=2))


if __name__ == "__main__":
    main()
