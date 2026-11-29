#!/usr/bin/env python3
"""Verify the same guest bytes and emit local-only measurements as JSON."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import resource
import subprocess
import time


def run(*args):
    start = time.perf_counter_ns()
    result = subprocess.run(args, check=True, capture_output=True, text=True, timeout=20)
    return result.stdout, (time.perf_counter_ns() - start) / 1_000_000


def identity(path):
    data = path.read_bytes()
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--native", required=True, type=Path)
    parser.add_argument("--wasmtime", required=True, type=Path)
    parser.add_argument("--browser-report", required=True, type=Path)
    parser.add_argument("--browser-host", required=True, type=Path)
    args = parser.parse_args()

    collected, native_ms = run(args.native, args.fixtures)
    # Linux reports KiB and Darwin reports bytes for ru_maxrss.
    rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    rss_bytes = rss if platform.system() == "Darwin" else rss * 1024
    rows = [json.loads(line) for line in collected.splitlines()]
    browser = json.loads(args.browser_report.read_text(encoding="utf-8"))
    assert browser["ok"]
    assert not browser["componentDirect"]

    guests = {lang: identity(args.fixtures / f"{lang}.wasm") for lang in ("c", "rust")}
    assert {row["language"]: row["sha256"] for row in browser["guests"]} == {
        language: guest["sha256"] for language, guest in guests.items()
    }
    assert {row["language"]: row["module_bytes"] for row in rows if "language" in row} == {
        language: guest["bytes"] for language, guest in guests.items()
    }

    component = args.fixtures / "component.wasm"
    assert identity(component) == {"bytes": browser["componentBytes"], "sha256": browser["componentSha256"]}
    result, component_ms = run(
        args.wasmtime, "run", "-C", "cache=no", "--invoke", "propose([0,255,18,128,90])", component,
    )
    assert json.loads(result) == [255, 0, 237, 127, 165]
    runtime, _ = run(args.wasmtime, "--version")
    files = sorted((args.fixtures / "adapted").iterdir())
    print(json.dumps({
        "host": {"platform": platform.platform(), "machine": platform.machine()},
        "guestArtifacts": guests,
        "native": {
            "executableBytes": args.native.stat().st_size,
            "processElapsedMs": native_ms,
            "processPeakRssBytes": rss_bytes,
            "cases": rows,
        },
        "browser": {**browser, "interpreterWasmBytes": args.browser_host.stat().st_size},
        "component": {
            **identity(component),
            "runtime": runtime.strip(),
            "processElapsedMs": component_ms,
            "browserAdapter": {file.name: file.stat().st_size for file in files},
        },
    }, indent=2))


if __name__ == "__main__":
    main()
