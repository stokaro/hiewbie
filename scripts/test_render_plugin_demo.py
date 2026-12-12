"""Regressions for faithful terminal selection, captions, and GIF timing."""

import json
from pathlib import Path
import tempfile
import unittest

from PIL import Image, ImageChops

from render_plugin_demo import read_cast, render_cast, TERMINAL_BOX


class PluginDemoRendererTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.directory = Path(self.temporary.name)

    def cast(self, events, *, filename="sample.cast", width=80, height=25):
        path = self.directory / filename
        header = {"version": 2, "width": width, "height": height, "title": "Plugin example"}
        path.write_text("\n".join(json.dumps(value) for value in [header, *events]) + "\n",
                        encoding="utf-8")
        return path

    def workflow(self):
        return [
            [0.1, "o", "\x1b[2J\x1b[HOpened fixture.bin"],
            [0.2, "m", "Open the fixture"],
            [0.3, "m", "F11 · Open Extensions"],
            [0.4, "o", "\x1b[2J\x1b[HExten"],
            [0.5, "o", "sions\r\nChecksum of the block"],
            [0.6, "m", "Enter · Calculate checksum"],
            [0.7, "o", "\x1b[2J\x1b[HCRC-32: CBF43926"],
            [0.8, "m", "[end]"],
            [0.9, "o", "\x1b[2J\x1b[HSHELL PROMPT AFTER EXIT"],
            [1.0, "m", "Exit viewer"],
        ]

    def test_screens_belong_to_previous_action_not_next_marker(self):
        recording = read_cast(self.cast(self.workflow()))
        self.assertEqual([frame.caption for frame in recording.snapshots], [
            "Open the fixture", "F11 · Open Extensions", "Enter · Calculate checksum",
        ])
        first, menu, result = recording.snapshots
        self.assertEqual(first.lines[0].rstrip(), "Opened fixture.bin")
        self.assertEqual(menu.lines[0].rstrip(), "Extensions")
        self.assertEqual(menu.lines[1].rstrip(), "Checksum of the block")
        self.assertEqual(result.lines[0].rstrip(), "CRC-32: CBF43926")
        self.assertEqual(result.capture_time_ms, 800)
        self.assertEqual(result.last_output_time_ms, 700)
        self.assertEqual(recording.selected_until_ms, 800)
        self.assertEqual(recording.capture_duration_ms, 1000)
        self.assertFalse(any("SHELL" in line for frame in recording.snapshots for line in frame.lines))

    def test_split_ansi_and_input_events_cannot_fabricate_terminal_characters(self):
        recording = read_cast(self.cast([
            [0.0, "o", "\x1b[2J\x1b[HABCD"],
            [0.1, "m", "Replace the second byte"],
            [0.2, "o", "\x1b[1;"],
            [0.3, "i", "THIS IS INPUT, NOT TERMINAL OUTPUT"],
            [0.4, "o", "2HX"],
            [0.5, "m", "[end]"],
        ]))
        self.assertEqual(recording.snapshots[0].lines[0].rstrip(), "AXCD")
        terminal = "\n".join(recording.snapshots[0].lines)
        self.assertNotIn("Replace", terminal)
        self.assertNotIn("INPUT", terminal)

    def test_end_marker_is_required_so_exit_is_never_guessed(self):
        path = self.cast([[0.0, "m", "Run"], [0.1, "o", "Result"], [0.2, "o", "\x1b[2J"]])
        with self.assertRaisesRegex(ValueError, r"\[end\]"):
            read_cast(path)

    def test_empty_startup_is_omitted_but_real_unchanged_actions_are_retained(self):
        recording = read_cast(self.cast([
            [0.0, "m", "Startup"],
            [0.1, "m", "Open file"],
            [0.2, "o", "Real bytes"],
            [0.3, "m", "Inspect unchanged output"],
            [0.4, "m", "[end]"],
        ]))
        self.assertEqual([frame.caption for frame in recording.snapshots],
                         ["Open file", "Inspect unchanged output"])
        self.assertEqual(recording.snapshots[0].lines, recording.snapshots[1].lines)

    def test_resize_is_rejected_instead_of_cropping_captured_content(self):
        with self.assertRaisesRegex(ValueError, "80-by-25"):
            read_cast(self.cast(self.workflow(), width=120))
        with self.assertRaisesRegex(ValueError, "fixed 80-by-25"):
            read_cast(self.cast([
                [0.0, "m", "Open"], [0.1, "o", "Content"],
                [0.2, "r", "120x40"], [0.3, "m", "[end]"],
            ]))

    def test_out_of_order_output_is_rejected_instead_of_reordered(self):
        with self.assertRaisesRegex(ValueError, "out-of-order"):
            read_cast(self.cast([
                [0.0, "m", "Open"], [0.3, "o", "Second"],
                [0.2, "o", "First"], [0.4, "m", "[end]"],
            ]))

    def test_gif_has_reading_times_distinct_from_capture_and_review_images(self):
        cast = self.cast(self.workflow())
        gif, poster, sheet = [self.directory / name for name in ("demo.gif", "poster.png", "sheet.png")]
        metadata = render_cast(cast, gif, hold_ms=1500, poster_path=poster, contact_sheet_path=sheet)
        self.assertEqual(metadata["frames"], 3)
        self.assertEqual(metadata["duration_ms"], 4500)
        self.assertEqual(metadata["capture_duration_ms"], 1000)
        self.assertEqual(metadata["selected_until_ms"], 800)
        self.assertEqual(len(metadata["source_sha256"]), 64)
        with Image.open(gif) as animation:
            self.assertEqual(animation.n_frames, 3)
            self.assertEqual(animation.size, (metadata["width"], metadata["height"]))
            delays = []
            for index in range(animation.n_frames):
                animation.seek(index)
                delays.append(animation.info["duration"])
            self.assertEqual(delays, [1500, 1500, 1500])
        with Image.open(poster) as image:
            self.assertEqual(image.size, (metadata["width"], metadata["height"]))
        with Image.open(sheet) as image:
            self.assertEqual(image.width, 1200)

    def test_caption_changes_only_pixels_outside_captured_terminal(self):
        posters = []
        for index, caption in enumerate(("F11 · Open Extensions", "Another external caption")):
            cast = self.cast([
                [0.0, "o", "\x1b[2J\x1b[H\x1b[31;44;1mCaptured text\x1b[0m\x1b[?25l"],
                [0.1, "m", caption], [0.2, "m", "[end]"],
            ], filename=f"{index}.cast")
            poster = self.directory / f"{index}.png"
            render_cast(cast, self.directory / f"{index}.gif", title="Same title", poster_path=poster)
            with Image.open(poster) as image:
                posters.append(image.copy())
        difference = ImageChops.difference(posters[0], posters[1])
        self.assertIsNone(difference.crop(TERMINAL_BOX).getbbox())
        self.assertIsNotNone(difference.getbbox())


if __name__ == "__main__":
    unittest.main()
