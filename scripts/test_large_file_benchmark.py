#!/usr/bin/env python3
"""Regression checks for the reproducible large-file resource benchmark."""

import pathlib
import tempfile
import unittest
from unittest import mock

import large_file_benchmark as benchmark


class LargeFileBenchmarkTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = pathlib.Path(temporary.name)

    def test_dense_and_sparse_fixtures_are_deterministic(self):
        dense = self.root / "dense.bin"
        sparse = self.root / "sparse.bin"
        dense_record = benchmark.create_fixture(dense, 2 * benchmark.MIB, sparse=False)
        sparse_record = benchmark.create_fixture(sparse, 8 * benchmark.MIB, sparse=True)

        self.assertEqual(dense_record["logical_bytes"], 2 * benchmark.MIB)
        self.assertEqual(sparse_record["logical_bytes"], 8 * benchmark.MIB)
        self.assertEqual(dense.read_bytes()[:256], bytes(range(255)) + b"\x00")
        with sparse.open("rb") as stream:
            self.assertEqual(stream.read(18), b"large-file-budget\0")
            stream.seek(8 * benchmark.MIB - 4096)
            self.assertEqual(stream.read(255), bytes(range(255)))

    def test_budget_violations_name_every_failed_dimension(self):
        report = {
            "interactions": {
                name: {
                    "startup_seconds": 2.0,
                    "goto_seconds": 2.0,
                    "viewport_max_seconds": 2.0,
                    "search_progress_seconds": 2.0,
                    "cancel_seconds": 2.0,
                }
                for name in ("sparse", "dense")
            },
            "transfers": [
                {
                    "action": "copy",
                    "elapsed_seconds": 2.0,
                    "allocated_bytes_after": 6,
                    "block_bytes": 1,
                }
            ],
            "resources": {"peak_descendant_rss_bytes": 2},
        }
        budgets = {
            "startup_seconds": 1.0,
            "goto_seconds": 1.0,
            "viewport_seconds": 1.0,
            "search_progress_seconds": 1.0,
            "cancel_seconds": 1.0,
            "transfer_seconds": 1.0,
            "peak_descendant_rss_bytes": 1,
        }

        failures = benchmark.violations(report, budgets)

        self.assertEqual(len(failures), 13)
        self.assertTrue(any("sparse.startup_seconds" in item for item in failures))
        self.assertTrue(any("transfer.copy" in item for item in failures))
        self.assertTrue(any("peak descendant RSS" in item for item in failures))

    def test_missing_measurements_fail_closed(self):
        self.assertEqual(
            benchmark.violations({}, benchmark.TIERS["fast"]),
            ["interaction measurements are missing"],
        )

    def test_source_commit_is_exact_and_can_be_supplied_without_git(self):
        commit = "a" * 40
        with mock.patch.object(
            benchmark.subprocess, "check_output", return_value=commit + "\n"
        ):
            self.assertEqual(benchmark.source_commit(None), commit)
        self.assertEqual(benchmark.source_commit(commit), commit)
        for invalid in ("a" * 39, "A" * 40, "main", commit + "\n"):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                benchmark.source_commit(invalid)


if __name__ == "__main__":
    unittest.main()
