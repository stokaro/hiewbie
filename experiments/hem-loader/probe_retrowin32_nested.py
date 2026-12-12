#!/usr/bin/env python3
"""Run the generated in-guest HEM callback fixture through the interpreter."""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
from pathlib import Path
import subprocess


EXPECTED = [
    "loaded PE32 DLL",
    "Hem_Load registered entry and unload",
    "two callbacks returned while their HEM gateway calls were active",
    "FreeLibrary returned success",
]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def validate(stdout: str, returncode: int) -> list[str]:
    lines = stdout.splitlines()
    if returncode != 0:
        raise ValueError(f"nested callback guest exited {returncode}")
    if lines != EXPECTED:
        raise ValueError(f"unexpected nested callback trace: {lines!r}")
    return lines


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("interpreter", type=Path)
    parser.add_argument("build_directory", type=Path)
    args = parser.parse_args()
    interpreter = args.interpreter.resolve(strict=True)
    build = args.build_directory.resolve(strict=True)
    host = build / "host.exe"
    module = build / "hemprobe.dll"
    completed = subprocess.run(
        [interpreter, "--exit-after", "200000", host.name],
        cwd=build,
        capture_output=True,
        text=True,
        timeout=15,
        check=False,
    )
    lines = validate(completed.stdout, completed.returncode)
    print(json.dumps({
        "schema": 1,
        "host": {"system": platform.system(), "machine": platform.machine()},
        "interpreter": {"path": interpreter.name, "sha256": sha256(interpreter)},
        "guest": {
            "host_sha256": sha256(host),
            "module_sha256": sha256(module),
            "exit_code": completed.returncode,
            "stdout": lines,
        },
        "assertion": {
            "gateway_calls": 2,
            "callbacks_completed_while_gateway_active": 2,
            "nested_callback_return_and_payload_validated": True,
            "boundary": "in-guest-x86-only",
            "portable_host_reentry_qualified": False,
        },
    }, indent=2))


if __name__ == "__main__":
    main()
