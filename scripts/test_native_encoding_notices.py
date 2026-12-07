"""Generated UCM data must retain its notices outside Cargo's package graph."""

import json
import unittest
from unittest import mock
import tempfile
from pathlib import Path

import build_web


class EncodingDataNoticeTests(unittest.TestCase):
    def test_browser_packaging_retains_license_source_headers_and_manifest(self):
        notices = build_web.encoding_data_notices()
        prefix = "notices/native-encodings/"
        self.assertEqual(set(notices), {prefix + name for name in ("ICU-LICENSE.txt", "source-notices.txt", "manifest.json")})
        self.assertIn(b"UNICODE LICENSE V3", notices[prefix + "ICU-LICENSE.txt"])
        manifest = json.loads(notices[prefix + "manifest.json"])
        for profile in manifest["profiles"]:
            self.assertIn(profile["source"].encode(), notices[prefix + "source-notices.txt"])
        self.assertGreaterEqual(manifest["unique_mappings"], 80)

    def test_missing_data_notice_fails_packaging(self):
        with tempfile.TemporaryDirectory() as directory:
            with mock.patch.object(build_web, "ROOT", Path(directory)):
                with self.assertRaises(FileNotFoundError):
                    build_web.encoding_data_notices()


if __name__ == "__main__":
    unittest.main()
