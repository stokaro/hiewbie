#!/usr/bin/env python3
"""Validate and summarize the standalone decoder checkpoint experiment."""

import json
from math import ceil
from pathlib import Path
from statistics import median
import sys


def summarize_lookup(native, browser):
    print("| Codec | KiB | Path | Native CPU p50/p95 µs | WASM CPU p50/p95 µs | Allocations (native / WASM) | Peak bytes (native / WASM) |")
    print("| --- | ---: | --- | ---: | ---: | ---: | ---: |")
    checksums = {}
    for case in range(12):
        codec = "CP866" if case % 2 else "CP437"
        kib = 64 if case < 6 else 512
        path = ("Legacy lookup", "Catalog lookup", "Streaming decoder")[(case // 2) % 3]
        times = []
        allocations = []
        peaks = []
        for rows in (native, browser):
            runs = [row for row in rows if row["case"] == case]
            assert len(runs) == 21, (case, len(runs))
            metrics = runs[0]["metrics"]
            assert all(row["metrics"] == metrics for row in runs), case
            size, _, _, _, count, retained, peak, checksum, consumed = metrics
            assert size == consumed == kib * 1024, (case, metrics)
            assert count == retained == peak == 0, (case, metrics)
            assert checksums.setdefault((codec, kib), checksum) == checksum, (case, metrics)
            cpu = sorted(row["cpu_ns"] for row in runs)
            assert cpu[0] >= 0, case
            times.append(f"{median(cpu) / 1000:.1f} / {cpu[ceil(0.95 * len(cpu)) - 1] / 1000:.1f}")
            allocations.append(str(count))
            peaks.append(str(peak))
        print(f"| {codec} | {kib} | {path} | {' | '.join(times)} | "
              f"{' / '.join(allocations)} | {' / '.join(peaks)} |")


native_path, browser_path = map(Path, sys.argv[1:3])
native = [json.loads(line) for line in native_path.read_text().splitlines()]
browser = json.loads(browser_path.read_text())
print(browser["userAgent"])

if sys.argv[3:] == ["--lookup"]:
    summarize_lookup(native, browser["results"])
    sys.exit(0)
assert not sys.argv[3:], sys.argv[3:]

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
        assert a[0] == a[4] == b[4] == 0, (case, a, b)
    codec = "ISO-2022-JP" if case & 1 else "Shift JIS"
    access = "Permuted" if case & 2 else "Sequential"
    cache = "Warm" if case & 4 else "Cold"
    context = "Continuous" if case & 8 else "Periodic"
    seeks = a[8]
    native_cpu = median(row["cpu_ns"] for row in native_runs) / seeks / 1000
    browser_cpu = median(row["cpu_ns"] for row in browser_runs) / seeks / 1000
    print(f"| {codec} | {access} | {context} | {cache} | {native_cpu:.2f} | {browser_cpu:.2f} | "
          f"{a[0]/seeks:.0f} | {a[4]} / {b[4]} | {a[5]} / {b[5]} |")
