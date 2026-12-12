#!/usr/bin/env python3
"""Replay the original HEM adapter fixtures in the pinned retrowin32 interpreter."""

import argparse
import asyncio
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import sys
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
PATCH_LINE = re.compile(r"patch ([0-9A-F]{8}) 0000([0-9A-F]{4})")
BASELINE_LINE = re.compile(r"baseline ([0-9A-F]{2048})")
MAX_GUEST_OUTPUT = 64 << 10
GUEST_DEADLINE_SECONDS = 15


def bounded_file(path, limit):
    with path.open("rb") as handle:
        data = handle.read(limit + 1)
    if not data or len(data) > limit:
        raise ValueError(f"invalid fixture size for {path.name}")
    return data


def patch_report(lines, expected):
    result = []
    baseline = None
    for line in lines:
        if line.startswith("baseline "):
            match = BASELINE_LINE.fullmatch(line)
            if baseline is not None or match is None:
                raise ValueError("unexpected baseline record")
            baseline = bytes.fromhex(match[1])
            continue
        if not line.startswith("patch "):
            continue
        match = PATCH_LINE.fullmatch(line)
        if match is None or len(result) == expected:
            raise ValueError("unexpected patch record")
        offset, word = (int(field, 16) for field in match.groups())
        before, after = word >> 8, word & 0xFF
        if offset >= 1024 or before == after or (result and offset <= result[-1]["offset"]):
            raise ValueError("invalid or unordered patch byte")
        result.append({"offset": offset, "before": before, "after": after})
    if baseline is None or len(result) != expected:
        raise ValueError("missing edit evidence; build the guest with PROBE_EDIT_REPORT")
    if any(baseline[change["offset"]] != change["before"] for change in result):
        raise ValueError("patch byte differs from the declared baseline")
    return {"baseline": baseline.hex(), "changes": result}


class OutputLimit(Exception):
    pass


async def run_guest(args, cwd, deadline=GUEST_DEADLINE_SECONDS, output_limit=MAX_GUEST_OUTPUT):
    """Drain both pipes under one deadline and aggregate output limit."""
    process_group = os.name == "posix"
    process = await asyncio.create_subprocess_exec(
        *args, cwd=cwd, env={}, stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.PIPE, start_new_session=process_group,
    )
    stdout = bytearray()
    remaining = output_limit

    async def drain(stream, capture):
        nonlocal remaining
        while chunk := await stream.read(4096):
            if len(chunk) > remaining:
                if capture:
                    stdout.extend(chunk[:remaining])
                remaining = 0
                raise OutputLimit
            remaining -= len(chunk)
            if capture:
                stdout.extend(chunk)

    drains = [
        asyncio.create_task(drain(process.stdout, True)),
        asyncio.create_task(drain(process.stderr, False)),
    ]

    async def finish():
        await asyncio.gather(*drains)
        await process.wait()

    failure = None
    try:
        await asyncio.wait_for(finish(), timeout=deadline)
    except OutputLimit:
        failure = "output-limit"
    except asyncio.TimeoutError:
        failure = "timeout"
    finally:
        if failure is not None or process.returncode is None:
            try:
                if process_group:
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except PermissionError:
                        if process.returncode is None:
                            process.kill()
                else:
                    process.kill()
            except ProcessLookupError:
                pass
            except PermissionError:
                failure = "termination-denied"
        for task in drains:
            task.cancel()
        await asyncio.gather(*drains, return_exceptions=True)
        # A terminated process can have buffered output left in its transports.
        try:
            await asyncio.wait_for(process.wait(), timeout=1)
        except asyncio.TimeoutError:
            failure = failure or "cleanup-timeout"
    return process.returncode, bytes(stdout), failure


def replay(interpreter, exe, module_name, module, expected, report_count=None, snapshot=None):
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
        if snapshot is not None:
            (root / "hem-document").write_bytes(snapshot)
        exit_code, output, failure = asyncio.run(run_guest(
            [interpreter, "--exit-after", "500000", "probe.exe"], root,
        ))
    stdout = output.decode("ascii", errors="replace").splitlines()
    observed = [line for line in stdout if line in required]
    passed = failure is None and exit_code == 0 and stdout[-1:] == required[-1:] and observed == required
    result = {
        "expected": required,
        "guest_exit": exit_code,
        "passed": passed,
        "trace": stdout,
    }
    if failure is not None:
        result["failure"] = failure
    if passed and report_count is not None:
        result["edit"] = patch_report(stdout, report_count)
        if snapshot is not None and bytes.fromhex(result["edit"]["baseline"]) != snapshot:
            raise ValueError("guest did not read the active document snapshot")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("interpreter", type=Path)
    parser.add_argument("build_dir", type=Path)
    parser.add_argument("pe_module", type=Path)
    parser.add_argument("xor_module", type=Path)
    parser.add_argument("--transaction-report", action="store_true", help="require guest patch-byte evidence")
    parser.add_argument("--editor-document", action="store_true", help="read a 1024-byte snapshot from stdin")
    args = parser.parse_args()
    snapshot = sys.stdin.buffer.read(1025) if args.editor_document else None
    if snapshot is not None and (len(snapshot) != 1024 or not args.transaction_report):
        parser.error("--editor-document requires --transaction-report and exactly 1024 input bytes")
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
            report_count = None
            if args.transaction_report:
                report_count = {"pe": 1, "xor": 4}[kind] if name_of_policy == "accept" else 0
            try:
                results[kind][name_of_policy] = replay(
                    interpreter, executable, name, raw_module, EXPECTED[kind][policy], report_count, snapshot,
                )
            except ValueError as error:
                parser.error(f"{kind} / {name_of_policy}: {error}")
    print(json.dumps(results, indent=2))
    return 0 if all(case["passed"] for module in results.values() for case in module.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
