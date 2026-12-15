#!/usr/bin/env python3
"""Offline tests for portable HEM qualification trace comparison."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_hem_qualification_trace as check  # noqa: E402


class TraceTests(unittest.TestCase):
    def setUp(self):
        self.record = {
            "engine": {"revision": "abc"},
            "profiles": {"p": {"trace": ["hem\tm.hem\texecution\tGetData"]}},
        }

    def test_an_exact_trace_passes(self):
        self.assertEqual(
            check.compare(self.record, "p", ["hem\tm.hem\texecution\tGetData"], "abc"),
            [],
        )

    def test_a_new_safe_call_is_drift_not_a_runtime_denial(self):
        problems = check.compare(
            self.record,
            "p",
            ["hem\tm.hem\texecution\tGetData", "hem\tm.hem\texecution\tNames"],
            "abc",
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("newly reached operations", problems[0])
        self.assertIn("Names", problems[0])

    def test_an_engine_pin_change_demands_replay(self):
        problems = check.compare(self.record, "p", ["hem\tm.hem\texecution\tGetData"], "def")
        self.assertEqual(len(problems), 1)
        self.assertIn("replay every qualified profile", problems[0])


if __name__ == "__main__":
    unittest.main()
