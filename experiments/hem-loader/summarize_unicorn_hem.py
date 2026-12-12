#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Reduce raw Unicorn HEM probe reports into checked portable evidence."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


EXPECTED_HASH = "8b8c67b8f59d6b814ce1b4b5838f7dc6a064f08186e3a18508e2196bd77f7b47"
EXPECTED_BASES = ("0x2a000000", "0x10000000")
EXPECTED_SCHEDULING = ("all-gates", "ui-only")
EXPECTED_CASES = 5
EXPECTED_REPEATS = 200


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def load_report(path: Path) -> dict[str, Any]:
    try:
        report = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"cannot read {path.name}: {error}") from error
    require(isinstance(report, dict), f"{path.name}: report must be an object")
    return report


def validate_report(report: dict[str, Any], source: str) -> None:
    require(report.get("schema_version") == 1, f"{source}: unsupported schema")
    require(report.get("status") == "pass", f"{source}: probe did not pass")
    require(report.get("dll_sha256") == EXPECTED_HASH, f"{source}: module hash differs")
    require(report.get("input_unchanged") is True, f"{source}: input changed")
    require(
        report.get("native_windows_baseline") is False,
        f"{source}: native Windows evidence is a separate record",
    )
    runs = report.get("runs")
    require(isinstance(runs, list), f"{source}: runs must be a list")
    expected = {(base, scheduling) for base in EXPECTED_BASES for scheduling in EXPECTED_SCHEDULING}
    actual = {(run.get("load_base"), run.get("scheduling")) for run in runs}
    require(actual == expected and len(runs) == len(expected), f"{source}: incomplete run matrix")
    for run in runs:
        cases = run.get("cases")
        require(
            isinstance(cases, list) and len(cases) == EXPECTED_CASES,
            f"{source}: each run must retain {EXPECTED_CASES} functional cases",
        )
        require(
            all(case.get("exact_document_match") is True for case in cases),
            f"{source}: a functional case did not match exact bytes",
        )
        warm = run.get("warm_operation_us")
        require(isinstance(warm, dict), f"{source}: warm timing summary is absent")
        require(
            warm.get("count") == EXPECTED_REPEATS,
            f"{source}: expected {EXPECTED_REPEATS} warm operations per run",
        )


def reduced_result(report: dict[str, Any], path: Path) -> dict[str, Any]:
    host = report["host_execution"]
    execution = (
        f"native {report['machine']} process emulating x86-32"
        if host.get("macos") or host.get("linux")
        else "host process emulating x86-32"
    )
    runs = report["runs"]
    result: dict[str, Any] = {
        "raw_report": f"docs/evidence/{path.name}",
        "host": report["platform"],
        "execution": execution,
        "status": report["status"],
        "exact_document_matches": sum(len(run["cases"]) for run in runs),
        "input_unchanged": report["input_unchanged"],
        "process_peak_rss_bytes": report["process_peak_rss_bytes"],
    }
    for scheduling in EXPECTED_SCHEDULING:
        result[f"{scheduling.replace('-', '_')}_us"] = [
            {
                "load_base": base,
                "initialization_us": round(next(
                    run["initialization_us"]
                    for run in runs
                    if run["load_base"] == base and run["scheduling"] == scheduling
                ), 3),
                "p50": round(next(
                    run["warm_operation_us"]["p50"]
                    for run in runs
                    if run["load_base"] == base and run["scheduling"] == scheduling
                ), 3),
                "p95": round(next(
                    run["warm_operation_us"]["p95"]
                    for run in runs
                    if run["load_base"] == base and run["scheduling"] == scheduling
                ), 3),
            }
            for base in EXPECTED_BASES
        ]
    return result


def summarize(paths: list[Path]) -> dict[str, Any]:
    require(len(paths) >= 2, "at least two host reports are required")
    reports = [load_report(path) for path in paths]
    for path, report in zip(paths, reports, strict=True):
        validate_report(report, path.name)

    first = reports[0]
    for report in reports[1:]:
        require(report["unicorn"] == first["unicorn"], "Unicorn versions differ")
        require(report["pefile"] == first["pefile"], "pefile versions differ")
        require(report["resource_limits"] == first["resource_limits"], "resource limits differ")
        require(report["timing_scope"] == first["timing_scope"], "timing scopes differ")

    runs = first["runs"]
    mapped = {run["mapped_guest_bytes"] for run in runs}
    require(len(mapped) == 1, "guest mapping changed across runs")
    gate_ids = {
        event["id"]
        for report in reports
        for run in report["runs"]
        for case in run["cases"]
        for event in case["trace"]
    }
    return {
        "schema_version": 2,
        "generated_by": "experiments/hem-loader/summarize_unicorn_hem.py",
        "scope": "Development-only CPU and HiewGate scheduling oracle; not a production HEM runtime",
        "source": {
            "probe": "experiments/hem-loader/probe_unicorn_hem.py",
            "module": "PeEntryPointHere 1.05",
            "module_sha256": first["dll_sha256"],
            "module_bytes": first["dll_bytes"],
            "module_redistributed": False,
            "unicorn": first["unicorn"],
            "pefile": first["pefile"],
        },
        "method": {
            "functional_cases_per_platform": len(runs) * EXPECTED_CASES,
            "warm_runs_per_platform": len(runs) * EXPECTED_REPEATS,
            "load_bases": list(EXPECTED_BASES),
            "guest_mapped_bytes": mapped.pop(),
            "native_windows_baseline": False,
            "timing_scope": first["timing_scope"],
            "implemented_hiewgate_operations": len(gate_ids),
        },
        "results": [reduced_result(report, path) for report, path in zip(reports, paths, strict=True)],
        "limits": first["resource_limits"],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", type=Path, nargs="+")
    arguments = parser.parse_args()
    try:
        result = summarize(arguments.reports)
    except ValueError as error:
        parser.error(str(error))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
