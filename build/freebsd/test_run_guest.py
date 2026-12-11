"""Regression tests for the bounded FreeBSD guest driver."""

import io
import subprocess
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


class PoweroffTests(unittest.TestCase):
    """A child process stands in for QEMU and its serial console."""

    def wait(self, program, timeout=10):
        process = subprocess.Popen(
            [sys.executable, "-c", program],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        log = io.BytesIO()
        machine = run_guest.Console(process, log)
        try:
            machine.wait_for_poweroff(timeout)
        finally:
            process.kill()
            process.wait()
            process.stdin.close()
            process.stdout.close()
            machine.selector.close()
        return log.getvalue()

    def test_shutdown_output_is_recorded_and_cannot_block_the_guest(self):
        # More than any pipe buffer holds.
        log = self.wait("print('x' * 79 + '\\n', end='') or print('y' * 300_000); print('Uptime: 2m')")
        self.assertGreater(len(log), 300_000)
        self.assertIn(b"Uptime: 2m", log)

    def test_a_guest_that_stays_up_is_reported(self):
        with self.assertRaisesRegex(RuntimeError, "timed out waiting for the guest to power off"):
            self.wait("import time; print('# ', flush=True); time.sleep(60)", timeout=1)

    def test_a_failure_before_the_poweroff_is_reported(self):
        with self.assertRaisesRegex(RuntimeError, "exited with status 3"):
            self.wait("import time; print('\\nHIEWBIE_GUEST_FAILED=3', flush=True); time.sleep(60)")

    def test_a_failed_emulator_is_reported(self):
        with self.assertRaisesRegex(RuntimeError, "QEMU returned 2"):
            self.wait("raise SystemExit(2)")


if __name__ == "__main__":
    unittest.main()
