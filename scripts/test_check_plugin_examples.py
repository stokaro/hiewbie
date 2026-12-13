"""Tests for the example-plugin integration inventory gate."""

import json
from pathlib import Path
import tempfile
import unittest

import check_plugin_examples as checker


def sample_scenario(_demo):
    """Stable source for scenario identity tests."""


class PluginExampleInventoryTests(unittest.TestCase):
    def test_manifest_parser_keeps_repeated_declarations(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "sample.hxe"
            manifest.write_text(
                "hiewbie-extension 3\n"
                "id=sample\nname=Sample\nversion=1.0.0\n"
                "module=sample.wasm\nsha256=" + "0" * 64 + "\n"
                "input=document\n"
                "command=one:-:One:First\n"
                "command=two:-:Two:Second\n",
                encoding="utf-8",
            )
            schema, fields = checker.fields(manifest)
        self.assertEqual(schema, 3)
        self.assertEqual(fields["command"], ["one:-:One:First", "two:-:Two:Second"])

    def test_scenario_identity_includes_source_not_only_its_name(self):
        self.assertEqual(
            checker.scenario_name(sample_scenario),
            "test_check_plugin_examples::sample_scenario",
        )
        self.assertRegex(checker.scenario_digest(sample_scenario), r"^[0-9a-f]{64}$")

    def test_checked_in_inventory_has_unique_sorted_ids(self):
        inventory = json.loads((checker.ROOT / checker.INVENTORY).read_text(encoding="utf-8"))
        ids = [entry["id"] for entry in inventory["plugins"]]
        self.assertEqual(len(ids), 25)
        self.assertEqual(ids, sorted(set(ids)))

    def test_a_caption_names_the_commit_host_and_count_of_its_recording(self):
        commit = "3729872df2a6e69b7ef5d0dc3b04fc222b03447e"
        recorded = {
            "mz-header": {
                "source_commit": commit,
                "host": {"system": "Linux", "machine": "x86_64"},
            },
            "png-chunks": {"source_commit": commit, "host": {}},
        }

        def caption(count, short, full, host="Linux x86_64"):
            return (
                "![MZ](mz-header/native-demo.gif)\n\n"
                f"This example is one of the {count} native {host} PTY recordings. "
                f"It was built from [`{short}`](https://example.invalid/commit/{full}).\n\n"
                "### Browser engine\n\n"
                "Later text may link commit/0000000 freely.\n"
            )

        self.assertEqual(checker.caption_errors(caption(2, commit[:7], commit), recorded), [])
        stale = "40bee4b5d1bda38da1cb360def75eb1220803f1d"
        errors = checker.caption_errors(caption(25, stale[:7], stale, "macOS arm64"), recorded)
        self.assertEqual(len(errors), 4, errors)
        self.assertTrue(any("links 40bee4b5" in error for error in errors))
        self.assertTrue(any("names 40bee4b" in error for error in errors))
        self.assertTrue(any("counts 25" in error for error in errors))
        self.assertTrue(any("names macOS arm64" in error for error in errors))
        self.assertEqual(
            checker.caption_errors("![X](zip-entries/native-demo.gif)\n", recorded),
            ["index: zip-entries recording has no metadata"],
        )

    def test_checked_in_index_matches_the_recordings(self):
        errors = checker.validate(checker.ROOT, checker.scenarios())
        self.assertEqual([error for error in errors if error.startswith("index:")], [])


if __name__ == "__main__":
    unittest.main()
