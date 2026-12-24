"""Focus recovery must never send a batch twice."""

import os
import unittest
from unittest import mock

import macos_terminal_smoke as smoke


class KeyDelivery(unittest.TestCase):
    def setUp(self):
        self.window = object.__new__(smoke.TerminalApp)
        self.window.window = "window id 71"
        self.window.takes_keys = mock.Mock(return_value=True)
        shell = mock.patch.object(smoke, "osascript", return_value="")
        self.shell = shell.start()
        self.addCleanup(shell.stop)
        desktop = mock.patch.dict(os.environ, {"HIEWBIE_DISPOSABLE_DESKTOP": "1"})
        desktop.start()
        self.addCleanup(desktop.stop)

    def test_refocus_after_guard_declines_before_first_event(self):
        self.shell.side_effect = ["unfocused", ""]
        self.window.key("ctrl+p", "enter")
        self.window.takes_keys.assert_called_once_with()
        self.assertEqual(self.shell.call_count, 2)
        for call in self.shell.call_args_list:
            script = "\n".join(call.args)
            self.assertLess(script.index("window id 71"), script.index("key code 35"))
            self.assertLess(script.rindex('return "unfocused"'), script.index("key code 35"))
            self.assertLess(script.index("key code 35"), script.index("key code 36"))

    def test_never_retry_script_errors_after_possible_delivery(self):
        self.shell.side_effect = RuntimeError("key event failed")
        with self.assertRaisesRegex(RuntimeError, "key event failed"):
            self.window.key("ctrl+p", "enter")
        self.shell.assert_called_once()
        self.window.takes_keys.assert_not_called()

    def test_loss_on_a_shared_desktop_does_not_take_focus(self):
        del os.environ["HIEWBIE_DISPOSABLE_DESKTOP"]
        self.shell.return_value = "unfocused"
        with self.assertRaisesRegex(RuntimeError, "not in front"):
            self.window.key("ctrl+p")
        self.shell.assert_called_once()
        self.window.takes_keys.assert_not_called()

    def test_second_guard_failure_stops_the_batch(self):
        self.shell.return_value = "unfocused"
        with self.assertRaisesRegex(RuntimeError, "not in front"):
            self.window.key("ctrl+p")
        self.assertEqual(self.shell.call_count, 2)
        self.window.takes_keys.assert_called_once_with()

    def test_a_busy_application_gets_a_question_again(self):
        busy = RuntimeError("AppleScript failed: Terminal got an error: AppleEvent handler failed. (-10000)")
        with mock.patch.object(smoke.time, "sleep"):
            self.shell.side_effect = [busy, busy, "the screen"]
            self.assertEqual(self.window.screen(), "the screen")
            self.shell.side_effect = busy
            self.shell.reset_mock()
            with self.assertRaisesRegex(RuntimeError, "-10000"):
                self.window.dimensions()
            self.assertEqual(self.shell.call_count, smoke.READ_ATTEMPTS)

    def test_other_errors_and_changes_are_not_repeated(self):
        self.shell.side_effect = RuntimeError("AppleScript failed: no window (-1728)")
        with self.assertRaisesRegex(RuntimeError, "-1728"):
            self.window.screen()
        self.shell.assert_called_once()
        self.shell.reset_mock()
        self.shell.side_effect = RuntimeError("AppleScript failed: AppleEvent handler failed. (-10000)")
        with self.assertRaisesRegex(RuntimeError, "-10000"):
            self.window.resize(100, 40)
        self.shell.assert_called_once()
