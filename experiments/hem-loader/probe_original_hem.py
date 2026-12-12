#!/usr/bin/env python3
"""Replay the original HEM adapter fixtures in the pinned retrowin32 interpreter."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


MODULES = {
    "pe": ("peentrypointhere.hem", "8b8c67b8f59d6b814ce1b4b5838f7dc6a064f08186e3a18508e2196bd77f7b47"),
    "xor": ("xorblock.hem", "b11f2422f3f326afb1274615aa7da22e889f38505510cfa87cb3122b8eafc54c"),
}
POLICIES = ("accept", "cancel", "read-only")
EXPECTED = {
    "pe": [(0, 2, 2, 1), (0, 0, 0, 0), (302, 0, 0, 0)],
    "xor": [(0, 2, 1, 1), (0, 2, 0, 0), (0xFFFFFFEF, 0, 0, 0)],
}


def bounded_file(path, limit):
    with path.open("rb") as handle:
        data = handle.read(limit + 1)
    if not data or len(data) > limit:
        raise ValueError(f"invalid fixture size for {path.name}")
    return data


def replay(interpreter, exe, module_name, module, expected):
    entry, actions, reads, writes = expected
    outcome = "expected patch" if writes else "original document"
    required = [
        "module loaded",
        "init 00000000 0000010C",
        "initialized",
        f"entry {entry:08X} {actions:08X}",
        f"counts {reads:08X} {writes:08X}",
        "no HEM unload callback",
        "FreeLibrary returned success",
        f"staged bytes match the {outcome}",
    ]
    with tempfile.TemporaryDirectory(prefix="hem-original-") as temporary:
        root = Path(temporary)
        (root / "probe.exe").write_bytes(bounded_file(exe, 64 << 10))
        # This interpreter appends .dll to the original .hem filename.
        (root / f"{module_name}.dll").write_bytes(module)
        try:
            process = subprocess.run(
                [interpreter, "--exit-after", "500000", "probe.exe"],
                cwd=root, env={}, capture_output=True, timeout=15,
            )
        except subprocess.TimeoutExpired as error:
            return {
                "expected": required,
                "guest_exit": None,
                "passed": False,
                "timeout": True,
                "trace": (error.stdout or b"").decode("ascii", errors="replace").splitlines(),
            }
    stdout = process.stdout.decode("ascii", errors="replace").splitlines()
    observed = [line for line in stdout if line in required]
    passed = process.returncode == 0 and stdout[-1:] == required[-1:] and observed == required
    return {
        "expected": required,
        "guest_exit": process.returncode,
        "passed": passed,
        "trace": stdout,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("interpreter", type=Path)
    parser.add_argument("build_dir", type=Path)
    parser.add_argument("pe_module", type=Path)
    parser.add_argument("xor_module", type=Path)
    args = parser.parse_args()
    interpreter = args.interpreter.resolve(strict=True)
    results = {}
    for kind, module_path in (("pe", args.pe_module), ("xor", args.xor_module)):
        name, digest = MODULES[kind]
        raw_module = bounded_file(module_path, 64 << 10)
        if hashlib.sha256(raw_module).hexdigest() != digest:
            parser.error(f"{name} does not match the published original")
        results[kind] = {}
        for policy, name_of_policy in enumerate(POLICIES):
            executable = args.build_dir / f"{kind}-{policy}.exe"
            results[kind][name_of_policy] = replay(interpreter, executable, name, raw_module, EXPECTED[kind][policy])
    print(json.dumps(results, indent=2))
    return 0 if all(case["passed"] for module in results.values() for case in module.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
