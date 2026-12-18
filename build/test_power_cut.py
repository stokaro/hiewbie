"""Regression tests for the shared restart plan and power-cut loop."""

from pathlib import Path
import re
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import power_cut


class PlanTests(unittest.TestCase):
    def test_linux_runs_nine_exchange_and_four_fallback_cases_under_their_names(self):
        plan = power_cut.plan(["exchange", "fallback"], None)
        self.assertEqual(len(plan), 13)
        self.assertNotIn(("exchange", "before-link"), plan)
        names = [power_cut.case_name(*case) for case in plan]
        self.assertEqual(names[:9], [
            "before-checkpoint-sync", "before-checkpoint-publish", "after-checkpoint",
            "during-staging", "before-replace", "before-replaced-sync", "before-reopen",
            "after-save", "after-copy",
        ])
        self.assertEqual(names[9:], [
            "fallback-before-link", "fallback-before-replaced-sync", "fallback-before-reopen",
            "fallback-after-save",
        ])

    def test_exchange_is_the_default_publication(self):
        self.assertEqual({publication for publication, _ in power_cut.plan(None, None)}, {"exchange"})

    def test_without_an_exchange_every_boundary_runs_once_with_the_fallback(self):
        plan = power_cut.plan(None, None, exchange=False)
        self.assertEqual([boundary for _, boundary in plan], power_cut.BOUNDARIES)
        self.assertEqual({publication for publication, _ in plan}, {"fallback"})
        names = [power_cut.case_name(*case) for case in plan]
        self.assertIn("before-replace", names)
        self.assertIn("fallback-before-link", names)
        self.assertIn("after-copy", names)

    def test_selection_keeps_only_applicable_boundaries(self):
        self.assertEqual(power_cut.plan(["exchange"], ["before-link"]), [])
        self.assertEqual(power_cut.plan(["fallback"], ["before-link", "after-copy"]),
                         [("fallback", "before-link")])


class MountedTests(unittest.TestCase):
    def test_a_cut_inside_the_window_is_measured(self):
        console = b"HIEWBIE_RESTART_UPTIME mounted=10.5\nHIEWBIE_RESTART_UPTIME cut=12.0\n"
        self.assertAlmostEqual(power_cut.mounted_seconds(console, "case", 27), 1.5)

    def test_a_late_cut_is_refused(self):
        console = b"HIEWBIE_RESTART_UPTIME mounted=0\r\nHIEWBIE_RESTART_UPTIME cut=27\r\n"
        with self.assertRaisesRegex(RuntimeError, "27.0s after mounting"):
            power_cut.mounted_seconds(console, "case", 27)

    def test_a_missing_time_is_refused(self):
        with self.assertRaisesRegex(RuntimeError, "did not report"):
            power_cut.mounted_seconds(b"HIEWBIE_RESTART_UPTIME cut=1\n", "case", 60)


class BootTests(unittest.TestCase):
    """A child process stands in for QEMU and its serial console."""

    def boot(self, program, replies=(), cut=None, timeout=10):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "console.log"
            try:
                console, _ = power_cut.boot([sys.executable, "-c", program], "case", log, timeout,
                                            replies, cut)
            finally:
                self.logged = log.read_bytes()
        return console

    def test_replies_are_typed_in_order_and_the_cut_ends_the_guest(self):
        program = (
            "import sys, time\n"
            "print('login: ', flush=True)\n"
            "name = sys.stdin.readline().strip()\n"
            "print(f'{name}@guest # ', flush=True)\n"
            "print('echo ' + sys.stdin.readline().strip(), flush=True)\n"
            "print('HIEWBIE_RESTART_READY', flush=True)\n"
            "time.sleep(60)\n"
        )
        console = self.boot(program, ((rb"login: ", b"root\n"), (rb"root@[^\n]*# ", b"run\n")),
                            power_cut.READY)
        self.assertIn(b"echo run", console)
        self.assertTrue(console.endswith(b"HIEWBIE_RESTART_READY\n"))
        self.assertEqual(self.logged, console)

    def test_a_marker_before_the_last_reply_does_not_cut(self):
        program = (
            "import sys\n"
            "print('HIEWBIE_RESTART_READY', flush=True)\n"
            "print('# ', flush=True)\n"
            "sys.stdin.readline()\n"
        )
        with self.assertRaisesRegex(RuntimeError, "stopped before the power cut"):
            self.boot(program, ((rb"# ", b"go\n"),), power_cut.READY)

    def test_a_guest_failure_is_reported(self):
        program = "import time; print('HIEWBIE_RESTART_FAILED=mount', flush=True); time.sleep(60)"
        with self.assertRaisesRegex(RuntimeError, "guest failed at mount"):
            self.boot(program, cut=power_cut.EXIT)

    def test_a_guest_that_never_reaches_the_boundary_times_out(self):
        with self.assertRaisesRegex(RuntimeError, "did not finish in 1s"):
            self.boot("import time; time.sleep(60)", cut=power_cut.READY, timeout=1)

    def test_a_boot_without_a_cut_waits_for_the_guest_to_stop(self):
        console = self.boot("print('HIEWBIE_RESTART_EXIT=0')")
        self.assertRegex(console, re.compile(rb"HIEWBIE_RESTART_EXIT=0"))



class CaseTests(unittest.TestCase):
    """Fake boots return the consoles of the three phases."""

    def run_case(self, devices):
        common = b"HIEWBIE_RESTART_UPTIME mounted=10.0\nHIEWBIE_RESTART_UPTIME cut=10.5\n"
        consoles = {
            "prepare": common,
            "verify": common + (b"HIEWBIE_RESTART_RESULT boundary=after-checkpoint source=original"
                                b" record=CheckpointReady stages=1 checkpoints=1 reservations=0\n"
                                b"HIEWBIE_RESTART_EXIT=0\n"),
            "check": (b"HIEWBIE_RESTART_CHECK boundary=after-checkpoint stages=0 checkpoints=0"
                      b" reservations=0\nHIEWBIE_RESTART_EXIT=0\n"),
        }
        for phase, device in zip(consoles, devices):
            consoles[phase] = b"HIEWBIE_RESTART_DEVICE %s\n" % device + consoles[phase]

        def start(phase, label, log):
            return consoles[phase], 1.0

        return power_cut.run_case("fallback", "after-checkpoint", Path("out"), 27, start)

    def test_the_device_number_of_each_boot_is_recorded(self):
        case = self.run_case([b"65", b"65", b"65"])
        self.assertEqual(case["device_numbers"], ["65", "65", "65"])
        self.assertFalse(case["renumbered"])
        self.assertEqual(case["record"], "CheckpointReady")

    def test_a_device_number_change_before_recovery_is_recorded(self):
        case = self.run_case([b"54", b"65", b"65"])
        self.assertEqual(case["device_numbers"], ["54", "65", "65"])
        self.assertTrue(case["renumbered"])
        self.assertEqual(case["record"], "CheckpointReady")

    def test_a_device_number_change_after_recovery_is_recorded(self):
        case = self.run_case([b"65", b"65", b"54"])
        self.assertEqual(case["device_numbers"], ["65", "65", "54"])
        self.assertTrue(case["renumbered"])

    def test_a_guest_without_device_numbers_records_none(self):
        case = self.run_case([])
        self.assertNotIn("device_numbers", case)
        self.assertNotIn("renumbered", case)


if __name__ == "__main__":
    unittest.main()
