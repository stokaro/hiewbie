#!/usr/bin/env python3
"""Validate and summarize the standalone decoder checkpoint experiment."""

import json
from pathlib import Path
from statistics import median
import sys

native_path, browser_path = map(Path, sys.argv[1:])
native = [json.loads(line) for line in native_path.read_text().splitlines()]
browser = json.loads(browser_path.read_text())
print(browser["userAgent"])

print("| Codec | Access | Context | Cache | Native CPU µs/seek | WASM CPU µs/seek | Bytes read per seek | Allocations/batch (native / WASM) | Live bytes (native / WASM) |")
print("| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: |")
for case in range(16):
    native_runs = [row for row in native if row["case"] == case]
    browser_runs = [row for row in browser["results"] if row["case"] == case]
    for runs in (native_runs, browser_runs):
        assert len(runs) == 7, (case, len(runs))
        assert all(run["metrics"] == runs[0]["metrics"] for run in runs)
        assert all(run["cpu_ns"] >= 0 for run in runs)
    a = native_runs[0]["metrics"]
    b = browser_runs[0]["metrics"]
    assert a[:4] == b[:4] and a[7:] == b[7:], (case, a, b)
    assert a[2] <= 65_536 and b[2] <= 65_536
    assert a[5] < 256 * 1024 and b[5] < 256 * 1024
    if case & 4:
        assert a[0] == 0 and a[4] <= 1 and b[4] <= 1, (case, a, b)
    codec = "ISO-2022-JP" if case & 1 else "Shift JIS"
    access = "Permuted" if case & 2 else "Sequential"
    cache = "Warm" if case & 4 else "Cold"
    context = "Continuous" if case & 8 else "Periodic"
    seeks = a[8]
    native_cpu = median(row["cpu_ns"] for row in native_runs) / seeks / 1000
    browser_cpu = median(row["cpu_ns"] for row in browser_runs) / seeks / 1000
    print(f"| {codec} | {access} | {context} | {cache} | {native_cpu:.2f} | {browser_cpu:.2f} | "
          f"{a[0]/seeks:.0f} | {a[4]} / {b[4]} | {a[5]} / {b[5]} |")
