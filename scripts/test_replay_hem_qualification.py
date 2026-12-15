#!/usr/bin/env python3
"""Offline contract tests for the portable HEM qualification replay."""

from __future__ import annotations

import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import replay_hem_qualification as replay  # noqa: E402


class ReplayContractTests(unittest.TestCase):
    def test_profiles_cover_all_ten_qualified_artifacts(self):
        with tempfile.TemporaryDirectory() as temporary:
            profiles = replay.profiles(Path(temporary))
        self.assertEqual(len(profiles), 9)
        self.assertEqual(
            {name for profile in profiles for name, _ in profile.modules},
            {
                "PeEntryPointHere.hem",
                "XorBlock.hem",
                "GOTO.HEM",
                "BLOCK.HEM",
                "BL_MD5.HEM",
                "MBYTES2.HEM",
                "CRACK.HEM",
                "kiewtai.hem",
                "Sample1.hem",
                "Sample2.hem",
            },
        )

    def test_record_has_one_sorted_trace_for_every_profile(self):
        record = json.loads(replay.RECORD.read_text(encoding="utf-8"))
        with tempfile.TemporaryDirectory() as temporary:
            expected = {profile.name for profile in replay.profiles(Path(temporary))}
        self.assertEqual(set(record["profiles"]), expected)
        for profile in record["profiles"].values():
            self.assertEqual(profile["trace"], sorted(set(profile["trace"])))
            self.assertTrue(profile["artifacts"])

    def test_kiewtai_input_is_the_expected_two_section_pe32(self):
        image = replay.kiewtai_pe()
        self.assertEqual(len(image), 0xA00)
        self.assertEqual(image[:2], b"MZ")
        pe = struct.unpack_from("<I", image, 0x3C)[0]
        self.assertEqual(image[pe:pe + 4], b"PE\0\0")
        self.assertEqual(struct.unpack_from("<H", image, pe + 4)[0], 0x014C)
        self.assertEqual(struct.unpack_from("<H", image, pe + 6)[0], 2)
        self.assertEqual(struct.unpack_from("<H", image, pe + 24)[0], 0x010B)


if __name__ == "__main__":
    unittest.main()
