"""Regression tests for the FreeBSD release qualifier."""

from pathlib import Path
import unittest


class ReleaseArtifactTests(unittest.TestCase):
    def test_evidence_uses_frozen_artifacts_before_fixture_builds(self):
        script = Path(__file__).with_name("qualify.sh").read_text()
        snapshot = script.index('install -m 755 "$built_binary" "$release/hiewbie"')
        selected = script.index('binary="$release/hiewbie"')
        inspected = script.index('cargo xtask inspect "${inspect_args[@]}"')
        fixtures = script.index('cargo test "${tests[@]}"')
        packaged = script.index('cargo xtask package "${package_args[@]}"')

        self.assertLess(snapshot, selected)
        self.assertLess(selected, inspected)
        self.assertLess(inspected, fixtures)
        self.assertLess(fixtures, packaged)
        self.assertIn('helper="$release/hiewbie-hem-portable-host"', script)


if __name__ == "__main__":
    unittest.main()
