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


if __name__ == "__main__":
    unittest.main()
