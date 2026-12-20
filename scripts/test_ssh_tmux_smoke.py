"""F9 completion after tmux has rewritten the outer PTY output."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from pty_smoke import F9, PtySession, SmokeFailure
import ssh_tmux_smoke as replay


SAVED = b"ABC|abc|\xa5BC"
VIEW = ["hiewbie FUO", "A5 42 43", "9Files 10Quit"]


class TransportSaveTests(unittest.TestCase):
    def exercise(self, frames, *, replace=True, written=SAVED, tmux=True):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture = root / "input.bin"
            fixture.write_bytes(b"ABC|abc|ABC")
            session = PtySession(root / "editor", fixture, "transport")
            clock = session.started
            sent = False

            def read(*args, **kwargs):
                nonlocal clock, sent
                clock += 0.05
                if sent:
                    return False
                sent = True
                path = root / "changed" if replace else fixture
                path.write_bytes(written)
                if replace:
                    path.replace(fixture)
                # tmux can coalesce three frames without a backend style reset.
                session.output.extend(b"Finishing file replacement\rPublished\r\x1b[mA5 42 43 10Quit")
                return True

            def pane(*args):
                return frames.pop(0) if len(frames) > 1 else frames[0]

            with patch.object(session, "read_available", read), \
                    patch.object(session, "poll_editor", return_value=None), \
                    patch.object(replay.time, "monotonic", lambda: clock), \
                    patch.object(replay.os, "write", return_value=len(F9)), \
                    patch.object(replay, "visible_lines", side_effect=pane) as capture:
                replay.save_through_transport(session, root / "pane" if tmux else None, SAVED)
                return capture.call_count

    def test_waits_for_the_inner_saved_view_even_when_the_file_changed_first(self):
        frames = [
            ["hiewbie FWO EDITMODE", "A5 42 43", "9Update 10Trunc"],
            [VIEW[0], "Published", VIEW[1], VIEW[-1]],
            VIEW,
        ]
        self.assertEqual(self.exercise(frames), 3)

    def test_a_stale_or_incomplete_pane_is_not_a_saved_view(self):
        for frame in (
            ["FWO EDITMODE", "FUO", *VIEW[1:]], ["FUO EDITMODE", *VIEW[1:]],
            ["FUO", "A5 42 43", "9Update"], ["FUO", "A1 42 43", VIEW[-1]],
            ["FUO", "Finishing file replacement", *VIEW[1:]], ["FUO", "Published", *VIEW[1:]],
            ["FUO", "Verifying saved file", *VIEW[1:]],
        ):
            with self.subTest(frame=frame), self.assertRaises(SmokeFailure):
                self.exercise([frame])

    def test_the_saved_view_still_requires_replacement_and_exact_bytes(self):
        for change in ({"replace": False}, {"written": SAVED + b"x"}):
            with self.subTest(change=change), self.assertRaises(SmokeFailure):
                self.exercise([VIEW], **change)

    def test_direct_ssh_still_requires_the_raw_publication_redraw(self):
        with self.assertRaisesRegex(SmokeFailure, "publication frame"):
            self.exercise([VIEW], tmux=False)


if __name__ == "__main__":
    unittest.main()
