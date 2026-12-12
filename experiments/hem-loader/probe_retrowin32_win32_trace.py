#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Trace Win32 shims reached by original XorBlock in retrowin32."""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
from typing import Any


SOURCE_REVISION = "7c9243072755da54054bcaa9e1351371af638ded"
MODULE_SHA256 = "b11f2422f3f326afb1274615aa7da22e889f38505510cfa87cb3122b8eafc54c"
TRACE_PREFIX = "HIEWBIE_WIN32_TRACE\t"
# The pinned loader relocates the first external DLL to its first free region.
# This is the observed mapped range, not XorBlock's preferred image base.
MODULE_START = 0x00210000
MODULE_END = 0x0021C000
PANIC_STUBS = {
    "TerminateProcess",
    "GetOEMCP",
    "RtlUnwind",
    "LCMapStringA",
    "LCMapStringW",
    "GetStringTypeA",
    "GetStringTypeW",
}
POLICIES = {
    "accept": (0, 2, 1, 1),
    "cancel": (0, 2, 0, 0),
    "read-only": (0xFFFFFFEF, 0, 0, 0),
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def parse_trace(stderr: str) -> list[tuple[int, str]]:
    calls = []
    for line in stderr.splitlines():
        if not line.startswith(TRACE_PREFIX):
            continue
        fields = line.removeprefix(TRACE_PREFIX).split("\t", 1)
        if len(fields) != 2 or not fields[1]:
            raise ValueError("instrumented interpreter emitted an invalid Win32 trace")
        try:
            address = int(fields[0], 16)
        except ValueError as error:
            raise ValueError("instrumented interpreter emitted an invalid caller") from error
        calls.append((address, fields[1]))
    if not calls:
        raise ValueError("instrumented interpreter emitted no valid Win32 trace")
    return calls


def static_imports() -> set[str]:
    inventory = Path(__file__).with_name("inventory-observed.json")
    document = json.loads(inventory.read_text(encoding="utf-8"))
    for archive in document["archives"]:
        for member in archive.get("members", []):
            if member.get("path") != "XorBlock.hem":
                continue
            if member.get("sha256") != MODULE_SHA256:
                raise ValueError("inventory XorBlock hash differs")
            imports = member["pe"]["imports"]
            return {name for library in imports for name in library["names"]}
    raise ValueError("XorBlock is absent from the checked inventory")


def required_lines(expected: tuple[int, int, int, int]) -> list[str]:
    entry, actions, reads, writes = expected
    outcome = "expected patch" if writes else "original document"
    return [
        "module loaded",
        "init 00000000 0000010C",
        "initialized",
        f"entry {entry:08X} {actions:08X}",
        f"counts {reads:08X} {writes:08X}",
        "no HEM unload callback",
        "FreeLibrary returned success",
        f"staged bytes match the {outcome}",
    ]


def run_case(
    interpreter: Path,
    executable: Path,
    module: Path,
    expected: tuple[int, int, int, int],
) -> dict[str, Any]:
    with tempfile.TemporaryDirectory(prefix="hem-win32-trace-") as temporary:
        root = Path(temporary)
        (root / "probe.exe").write_bytes(executable.read_bytes())
        (root / "xorblock.hem.dll").write_bytes(module.read_bytes())
        result = subprocess.run(
            [str(interpreter), "--exit-after", "500000", "probe.exe"],
            cwd=root,
            env={},
            check=False,
            capture_output=True,
            text=True,
            timeout=15,
        )
    required = required_lines(expected)
    stdout = result.stdout.splitlines()
    observed = [line for line in stdout if line in required]
    if result.returncode != 0 or stdout[-1:] != required[-1:] or observed != required:
        raise RuntimeError(
            f"guest contract failed with exit {result.returncode}: {observed!r}"
        )
    process_calls = parse_trace(result.stderr)
    module_calls = [
        name for address, name in process_calls if MODULE_START <= address < MODULE_END
    ]
    if not module_calls:
        raise RuntimeError("XorBlock made no traced Win32 calls")
    unexpected = sorted(set(module_calls) - static_imports())
    if unexpected:
        raise RuntimeError(f"dynamic calls are absent from static imports: {unexpected!r}")
    panic_calls = sorted(set(module_calls) & PANIC_STUBS)
    if panic_calls:
        raise RuntimeError(f"XorBlock reached panic stubs: {', '.join(panic_calls)}")
    counts = Counter(module_calls)
    process_counts = Counter(name for _, name in process_calls)
    return {
        "guest_exit": result.returncode,
        "contract_trace": observed,
        "module_image_range": [hex(MODULE_START), hex(MODULE_END)],
        "win32_call_count": len(module_calls),
        "win32_calls_in_order": module_calls,
        "win32_call_counts": dict(sorted(counts.items())),
        "unique_win32_calls": sorted(counts),
        "process_win32_call_count": len(process_calls),
        "process_win32_call_counts": dict(sorted(process_counts.items())),
        "host_only_win32_calls": sorted(set(process_counts) - set(counts)),
        "panic_stub_calls": panic_calls,
    }


def execute(interpreter: Path, build_directory: Path, module: Path) -> dict[str, Any]:
    patch = Path(__file__).with_name("retrowin32-win32-trace.patch")
    for path in (interpreter, module, patch):
        if not path.is_file():
            raise ValueError(f"missing required file: {path.name}")
    if sha256(module) != MODULE_SHA256:
        raise ValueError("XorBlock module does not match the published original")
    cases = {}
    for index, (name, expected) in enumerate(POLICIES.items()):
        executable = build_directory / f"xor-{index}.exe"
        if not executable.is_file():
            raise ValueError(f"missing generated guest: {executable.name}")
        cases[name] = {
            "guest_sha256": sha256(executable),
            **run_case(interpreter, executable, module, expected),
        }
    reached = sorted(
        {call for case in cases.values() for call in case["unique_win32_calls"]}
    )
    imported = static_imports()
    import_matrix = [
        {
            "name": name,
            "interpreter_handler": "panic-stub" if name in PANIC_STUBS else "shimmed",
            "dynamic_status": "reached" if name in reached else "unreached",
        }
        for name in sorted(imported)
    ]
    return {
        "schema_version": 1,
        "status": "pass",
        "scope": "dynamic Win32 shim trace for three XorBlock gateway scenarios",
        "interpreter_source_revision": SOURCE_REVISION,
        "interpreter_sha256": sha256(interpreter),
        "instrumentation_patch": {
            "path": "experiments/hem-loader/retrowin32-win32-trace.patch",
            "sha256": sha256(patch),
            "behavior": "write Shim.name to stderr immediately before dispatch",
        },
        "module": {
            "name": "XorBlock 1.00",
            "sha256": MODULE_SHA256,
            "redistributed": False,
        },
        "cases": cases,
        "reached_win32_calls": reached,
        "static_win32_import_count": len(imported),
        "unreached_static_win32_imports": sorted(imported - set(reached)),
        "reached_panic_stubs": sorted(set(reached) & PANIC_STUBS),
        "static_panic_stubs": sorted(PANIC_STUBS),
        "import_matrix": import_matrix,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("interpreter", type=Path)
    parser.add_argument("build_directory", type=Path)
    parser.add_argument("xor_module", type=Path)
    arguments = parser.parse_args()
    try:
        report = execute(
            arguments.interpreter.resolve(strict=True),
            arguments.build_directory.resolve(strict=True),
            arguments.xor_module.resolve(strict=True),
        )
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
