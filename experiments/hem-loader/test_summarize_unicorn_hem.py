#!/usr/bin/env python3
# SPDX-License-Identifier: MIT

import copy
import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("summarize_unicorn_hem.py")
SPEC = importlib.util.spec_from_file_location("summarize_unicorn_hem", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
reducer = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = reducer
SPEC.loader.exec_module(reducer)


def report(system: str, machine: str) -> dict:
    runs = []
    for scheduling in reducer.EXPECTED_SCHEDULING:
        for index, base in enumerate(reducer.EXPECTED_BASES):
            runs.append(
                {
                    "load_base": base,
                    "scheduling": scheduling,
                    "initialization_us": 10.0 + index,
                    "mapped_guest_bytes": 147456,
                    "cases": [
                        {"exact_document_match": True, "trace": [{"id": case + 1}]}
                        for case in range(reducer.EXPECTED_CASES)
                    ],
                    "warm_operation_us": {
                        "count": reducer.EXPECTED_REPEATS,
                        "p50": 20.0 + index,
                        "p95": 30.0 + index,
                    },
                }
            )
    return {
        "schema_version": 1,
        "status": "pass",
        "platform": f"{system}-test-{machine}",
        "system": system,
        "machine": machine,
        "unicorn": "2.1.4",
        "pefile": "2024.8.26",
        "dll_sha256": reducer.EXPECTED_HASH,
        "dll_bytes": 12288,
        "input_unchanged": True,
        "native_windows_baseline": False,
        "host_execution": {"macos": system == "Darwin", "linux": system == "Linux"},
        "timing_scope": "test scope",
        "resource_limits": {"module_bytes": 65536},
        "process_peak_rss_bytes": 4096,
        "runs": runs,
    }


class UnicornHemReducerTests(unittest.TestCase):
    def write(self, directory: str, name: str, value: dict) -> Path:
        path = Path(directory) / name
        path.write_text(json.dumps(value), encoding="utf-8")
        return path

    def test_summary_is_derived_from_two_complete_raw_reports(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = [
                self.write(directory, "mac.json", report("Darwin", "arm64")),
                self.write(directory, "linux.json", report("Linux", "x86_64")),
            ]
            result = reducer.summarize(paths)
        self.assertEqual(result["schema_version"], 2)
        self.assertEqual(result["method"]["functional_cases_per_platform"], 20)
        self.assertEqual(result["method"]["warm_runs_per_platform"], 800)
        self.assertEqual(result["method"]["implemented_hiewgate_operations"], 5)
        self.assertEqual(result["results"][0]["exact_document_matches"], 20)
        self.assertEqual(result["results"][1]["raw_report"], "docs/evidence/linux.json")

    def test_incomplete_or_mismatched_reports_are_rejected(self):
        complete = report("Darwin", "arm64")
        incomplete = copy.deepcopy(complete)
        incomplete["runs"].pop()
        with self.assertRaisesRegex(ValueError, "incomplete run matrix"):
            reducer.validate_report(incomplete, "incomplete.json")
        mismatch = copy.deepcopy(complete)
        mismatch["runs"][0]["cases"][0]["exact_document_match"] = False
        with self.assertRaisesRegex(ValueError, "exact bytes"):
            reducer.validate_report(mismatch, "mismatch.json")


if __name__ == "__main__":
    unittest.main()
