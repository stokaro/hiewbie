"""Regression tests for the bounded FreeBSD guest driver."""

import sys
from pathlib import Path
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run_guest


class ShutdownTimeoutTests(unittest.TestCase):
    def test_arm64_tcg_has_time_for_orderly_poweroff(self):
        self.assertEqual(run_guest.SHUTDOWN_TIMEOUT_SECONDS["arm64"], 90)

    def test_amd64_shutdown_remains_bounded(self):
        self.assertEqual(run_guest.SHUTDOWN_TIMEOUT_SECONDS["amd64"], 30)


if __name__ == "__main__":
    unittest.main()
