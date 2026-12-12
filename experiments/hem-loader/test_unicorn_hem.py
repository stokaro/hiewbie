#!/usr/bin/env python3
# SPDX-License-Identifier: MIT

import importlib.util
import struct
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("probe_unicorn_hem.py")
SPEC = importlib.util.spec_from_file_location("probe_unicorn_hem", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
probe = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = probe
SPEC.loader.exec_module(probe)


class UnicornHemProbeTests(unittest.TestCase):
    def test_fixture_has_independently_expected_entry_point(self):
        for is_64_bit, magic, image_base in (
            (False, 0x10B, 0x400000),
            (True, 0x20B, 0x140000000),
        ):
            with self.subTest(is_64_bit=is_64_bit):
                data = probe.fixture(is_64_bit)
                self.assertEqual(len(data), 0x400)
                self.assertEqual(data[:2], b"MZ")
                self.assertEqual(data[0x80:0x84], b"PE\0\0")
                self.assertEqual(struct.unpack_from("<H", data, 0x98)[0], magic)
                self.assertEqual(struct.unpack_from("<I", data, 0xA8)[0], 0x1000)
                base_format, base_offset = ("<Q", 0xB0) if is_64_bit else ("<I", 0xB4)
                self.assertEqual(struct.unpack_from(base_format, data, base_offset)[0], image_base)

    def test_percentile_uses_the_recorded_nearest_rank_index(self):
        self.assertEqual(probe.percentile95([4.0]), 4.0)
        self.assertEqual(probe.percentile95([float(value) for value in range(1, 201)]), 190.0)
        with self.assertRaisesRegex(ValueError, "at least one"):
            probe.percentile95([])

    def test_peak_rss_units_are_explicit_for_both_hosts(self):
        self.assertEqual(probe.normalize_peak_rss_bytes(4096, "Darwin"), 4096)
        self.assertEqual(probe.normalize_peak_rss_bytes(4096, "Linux"), 4 * 1024 * 1024)
        with self.assertRaisesRegex(ValueError, "cannot be negative"):
            probe.normalize_peak_rss_bytes(-1, "Linux")

    def test_unrecognized_or_oversized_modules_are_rejected_before_emulation(self):
        with tempfile.TemporaryDirectory() as directory:
            wrong = Path(directory) / "wrong.hem"
            wrong.write_bytes(b"not a HEM")
            with self.assertRaisesRegex(ValueError, "hash-pinned"):
                probe.read_verified_module(wrong)
            wrong.write_bytes(bytes(probe.MAX_MODULE_BYTES + 1))
            with self.assertRaisesRegex(ValueError, "exceeds"):
                probe.read_verified_module(wrong)


if __name__ == "__main__":
    unittest.main()
