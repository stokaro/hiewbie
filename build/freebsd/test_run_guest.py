"""Regression tests for the bounded FreeBSD guest driver."""

import contextlib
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


class SuiteTimeoutTests(unittest.TestCase):
    def suites(self, program, timeout):
        process = subprocess.Popen(
            [sys.executable, "-c", program],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        machine = run_guest.Console(process, io.BytesIO())
        output = io.StringIO()
        try:
            with contextlib.redirect_stdout(output):
                run_guest.expect_suites(machine, timeout)
        finally:
            process.kill()
            process.wait()
            process.stdin.close()
            process.stdout.close()
            machine.selector.close()
        return output.getvalue()

    def test_only_the_emulated_arm64_guest_has_more_time(self):
        self.assertEqual(run_guest.SUITE_TIMEOUT_SECONDS, {"amd64": 120, "arm64": 420})

    def test_the_log_shows_the_time_that_the_suites_took(self):
        output = self.suites("print('test result: ok'); print('HIEWBIE_DECODE')", 10)
        self.assertRegex(output, r"^Guest suites took [0-9] of 10 seconds\.\n$")

    def test_a_guest_that_stops_in_a_suite_is_reported(self):
        with self.assertRaisesRegex(RuntimeError, "timed out waiting for b'HIEWBIE_DECODE'"):
            self.suites("import time; print('0% hashed', flush=True); time.sleep(60)", 1)


class GuestCommandTests(unittest.TestCase):
    def test_tcg_emulates_both_guests(self):
        amd64 = run_guest.guest_command("amd64", "media.iso", "tcg")
        self.assertEqual(amd64[:5], ["qemu-system-x86_64", "-machine", "q35,accel=tcg", "-cpu", "qemu64"])
        arm64 = run_guest.guest_command("arm64", "media.iso", "tcg")
        self.assertEqual(arm64[:5], ["qemu-system-aarch64", "-machine", "virt,accel=tcg", "-cpu", "cortex-a72"])

    def test_kvm_runs_the_x64_guest_on_the_host_cpu(self):
        command = run_guest.guest_command("amd64", "media.iso", "kvm")
        self.assertEqual(command[:5], ["qemu-system-x86_64", "-machine", "q35,accel=kvm", "-cpu", "host"])

    def test_kvm_is_refused_for_the_arm64_guest_and_unknown_accelerators(self):
        with self.assertRaisesRegex(SystemExit, "only under TCG"):
            run_guest.guest_command("arm64", "media.iso", "kvm")
        with self.assertRaisesRegex(SystemExit, "tcg or kvm"):
            run_guest.guest_command("amd64", "media.iso", "hvf")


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
