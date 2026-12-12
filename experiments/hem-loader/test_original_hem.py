"""Validate the bounded patch-byte format emitted by the generated guest host."""

import asyncio
from pathlib import Path
import sys
import unittest

from probe_original_hem import patch_report, run_guest


class PatchReportTests(unittest.TestCase):
    def setUp(self):
        self.baseline = "baseline " + "00" * 1024
        self.patch = "patch 000000A8 00000010"

    def test_exact_byte_report(self):
        self.assertEqual(
            patch_report([self.baseline, self.patch], 1),
            {"baseline": "00" * 1024, "changes": [{"offset": 0xA8, "before": 0, "after": 16}]},
        )

    def test_missing_and_duplicate_reports_fail(self):
        for records, count in (
            ([self.baseline], 1),
            ([self.patch], 1),
            ([self.baseline, self.baseline], 0),
            ([self.baseline, self.patch, self.patch], 2),
        ):
            with self.subTest(records=len(records), count=count), self.assertRaises(ValueError):
                patch_report(records, count)

    def test_out_of_range_wrong_baseline_and_false_changes_fail(self):
        for line in ("patch 00000400 00000010", "patch 000000A8 00000110", "patch 000000A8 00000000"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                patch_report([self.baseline, line], 1)


class GuestBudgetTests(unittest.TestCase):
    def run_child(self, script, **limits):
        return asyncio.run(run_guest([sys.executable, "-c", script], Path.cwd(), **limits))

    def test_limit_counts_both_pipes_and_caps_retained_bytes(self):
        for handle in (1, 2):
            with self.subTest(handle=handle):
                _, captured, error = self.run_child(
                    f"import os; os.write({handle}, b'x' * 65536)", output_limit=1024,
                )
                self.assertEqual(error, "output-limit")
                self.assertEqual(len(captured), 1024 if handle == 1 else 0)

    def test_timeout_and_fresh_successor(self):
        _, _, failure = self.run_child("import time; time.sleep(10)", deadline=0.15)
        self.assertEqual(failure, "timeout")
        self.assertEqual(self.run_child("print('successor')"), (0, b"successor\n", None))


if __name__ == "__main__":
    unittest.main()
