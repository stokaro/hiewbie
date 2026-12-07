"""Generated UCM data must retain its notices outside Cargo's package graph."""

import json
import subprocess
import sys
import unittest
from unittest import mock
import tempfile
from pathlib import Path

import build_web


class EncodingDataNoticeTests(unittest.TestCase):
    def test_notice_collection_does_not_require_python_311_tomllib(self):
        # The native Linux runners use Python 3.10. Model the missing stdlib
        # module in a fresh interpreter even when the local Python is newer.
        process = subprocess.run(
            [sys.executable, "-c", (
                "import sys\n"
                "sys.modules['tomllib'] = None\n"
                "import build_web\n"
                "notices = build_web.encoding_data_notices()\n"
                "assert 'notices/native-encodings/ICU-LICENSE.txt' in notices\n"
                "assert 'web_build_info' not in sys.modules\n"
            )],
            cwd=Path(__file__).resolve().parent,
            capture_output=True,
            text=True,
        )
        self.assertEqual(process.returncode, 0, process.stderr)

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
