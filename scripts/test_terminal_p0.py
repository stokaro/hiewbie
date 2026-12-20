"""Regressions for the UX-FRM-08 terminal driver, without a desktop."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import terminal_p0 as replay


class TerminalP0Tests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cases = replay.materialize(self.root / "p0")

    def test_launches_preserve_the_read_only_refusal_and_all_eight_reopens(self):
        launches = [(case["name"], stage) for case, stage in replay.launches(self.cases)]
        self.assertEqual(len(launches), 21)
        self.assertEqual(launches[:3], [("one", "read-only"), ("one", "run"), ("one", "reopen")])
        self.assertEqual([name for name, stage in launches if stage == "reopen"],
                         ["one", "restore", "discard", "history", "reverse", "all", "pe32", "pe64"])
        self.assertEqual(launches[-2:], [("find", "run"), ("cp866", "run")])

    def test_body_offset_or_wrong_edit_state_does_not_count_as_the_title(self):
        window = Mock()
        window.screen.side_effect = [
            "00000001 EDITMODE\nReplayed 4 commands at 00000002",
            "00000002\nReplayed 4 commands",
            "00000002 EDITMODE\nReplayed 4 commands",
        ]
        with patch.object(replay.time, "sleep"):
            replay.expect(window, "Replayed 4 commands", address="00000002", editing=True)
        self.assertEqual(window.screen.call_count, 3)

    def test_writes_during_launch_are_caught_before_any_save(self):
        window = Mock()
        window.screen.side_effect = ["00000000 FRO", "00000000 FRO\nthe document is open read-only"]

        def launch(root, command):
            (root / "p0/one.bin").write_bytes(b"XBCDEFGHIJKLMNOP")
            return window

        with self.assertRaisesRegex(RuntimeError, "one read-only.*contents"):
            replay.replay(Path("editor"), launch)
        window.key.assert_called_once_with("f3")
        window.finish.assert_not_called()
        window.close.assert_called_once()

    def test_timestamp_only_changes_fail_even_with_the_right_bytes(self):
        source = self.root / "p0/discard.bin"
        data, stamp = source.read_bytes(), source.stat().st_mtime_ns
        os.utime(source, ns=(stamp, stamp - 2_000_000_000))
        with self.assertRaisesRegex(RuntimeError, "modification time"):
            replay.verify_file(source, data, stamp)

    def test_unrestored_discipline_aborts_before_acknowledgment(self):
        with patch.object(replay.termios, "tcgetattr", side_effect=[[1], [2]]), \
                patch.object(replay.subprocess, "run") as run:
            with self.assertRaisesRegex(RuntimeError, "terminal discipline"):
                replay.supervise(Path("editor"), self.root)
        run.assert_called_once()
        self.assertFalse((self.root / "next-0").exists())


if __name__ == "__main__":
    unittest.main()
