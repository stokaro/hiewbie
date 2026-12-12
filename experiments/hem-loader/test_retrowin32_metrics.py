#!/usr/bin/env python3
# SPDX-License-Identifier: MIT

import importlib.util
import subprocess
import sys
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("probe_retrowin32_metrics.py")
SPEC = importlib.util.spec_from_file_location("probe_retrowin32_metrics", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
probe = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = probe
SPEC.loader.exec_module(probe)


class Retrowin32MetricProbeTests(unittest.TestCase):
    def test_percentile_uses_the_recorded_nearest_rank_index(self):
        values = [float(value) for value in range(1, 101)]
        self.assertEqual(probe.percentile95(values), 95.0)
        with self.assertRaisesRegex(ValueError, "at least one"):
            probe.percentile95([])

    def test_guest_output_requires_the_complete_fixture_contract(self):
        stdout = "\n".join(probe.EXPECTED_LINES) + "\n417 instrs in 5 ms: 0m/s\n"
        result = subprocess.CompletedProcess([], probe.EXPECTED_EXIT, stdout, "")
        self.assertEqual(probe.check_run(result), 5000.0)
        microseconds = "\n".join(probe.EXPECTED_LINES) + "\n417 instrs in 999.5µs: 0m/s\n"
        self.assertEqual(
            probe.check_run(
                subprocess.CompletedProcess([], probe.EXPECTED_EXIT, microseconds, "")
            ),
            999.5,
        )
        stderr_stats = "417 instrs in 1.25ms: 0m/s\n"
        self.assertEqual(
            probe.check_run(
                subprocess.CompletedProcess(
                    [], probe.EXPECTED_EXIT, "\n".join(probe.EXPECTED_LINES), stderr_stats
                )
            ),
            1250.0,
        )
        no_stats = "\n".join(probe.EXPECTED_LINES) + "\n"
        self.assertIsNone(
            probe.check_run(
                subprocess.CompletedProcess([], probe.EXPECTED_EXIT, no_stats, "")
            )
        )
        with self.assertRaisesRegex(RuntimeError, "missing expected guest output"):
            probe.check_run(
                subprocess.CompletedProcess([], probe.EXPECTED_EXIT, "417 instrs in 5 ms:\n", "")
            )


if __name__ == "__main__":
    unittest.main()
