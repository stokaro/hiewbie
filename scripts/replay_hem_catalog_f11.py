#!/usr/bin/env python3
"""Exercise the actual macOS F11 path without writing to the desktop clipboard."""

from __future__ import annotations

import argparse
import base64
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import hem_catalog_cases as catalog


def run(cache: Path, host: Path, target: str | None) -> None:
    if sys.platform != "darwin" or not host.is_file():
        raise SystemExit("the F11 catalog replay needs macOS and the portable helper")
    with tempfile.TemporaryDirectory(prefix="hem-catalog-") as directory:
        root = Path(directory).resolve()
        for variant, name in sorted({(case.variant, case.module) for case in catalog.CASES.values()}):
            shutil.copyfile(cache / "variants" / variant / name, root / name)
        for name, content in catalog.INPUTS.items():
            (root / name).write_bytes(content)
        (root / "expected.txt").write_bytes(base64.b64encode(catalog.DATA[0x82:0x93]))
        expected = catalog.c_array(catalog.DATA[0x10:0x20], "1")
        (root / "expected.c").write_bytes(expected.encode("ascii"))
        sink = root / "pbcopy"
        sink.write_text('#!/bin/sh\nexec /bin/cat > "$HIEWBIE_HEM_CATALOG/clipboard.txt"\n', encoding="ascii")
        sink.chmod(0o700)
        env = os.environ.copy()
        env.pop("SSH_CONNECTION", None)
        env.pop("SSH_TTY", None)
        env.update(HIEWBIE_HEM_HOST=str(host.resolve()), HIEWBIE_HEM_CATALOG=str(root),
                   PATH=f"{root}{os.pathsep}{env['PATH']}")
        prefix = "terminal::tests::hem_tests::catalog::"
        command = ["cargo", "test", "--locked", "-p", "hiewbie", "--bin", "hiewbie"]
        if target:
            command += ["--target", target]
        result = subprocess.run([*command, "--", prefix, "--test-threads=1", "--color=never"],
                                env=env, stdout=subprocess.PIPE, text=True, timeout=900)
        print(result.stdout, end="")
        result.check_returncode()
        for name in ("sub_block", "add_block", "file_walker", "base64", "mbytes2csrc",
                     "checksum_adjust", "lib_view", "el_torito"):
            if f"test {prefix}{name} ... ok" not in result.stdout.splitlines():
                raise SystemExit(f"missing F11 replay: {name}")
        for extension in ("txt", "c"):
            if (root / f"received.{extension}").read_bytes() != (root / f"expected.{extension}").read_bytes():
                raise SystemExit(f"the F11 clipboard sink did not receive expected.{extension}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", required=True, type=Path)
    parser.add_argument("--host", required=True, type=Path)
    parser.add_argument("--target", choices=("aarch64-apple-darwin", "x86_64-apple-darwin"))
    args = parser.parse_args()
    run(args.cache, args.host, args.target)
