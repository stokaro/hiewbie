"""Tests for the example-plugin integration inventory gate."""

import json
from pathlib import Path
import shutil
import tempfile
import unittest

import check_plugin_examples as checker
from hxe import pack_fixture


def sample_scenario(_demo):
    """Stable source for scenario identity tests."""


class PluginExampleInventoryTests(unittest.TestCase):
    def test_manifest_parser_keeps_repeated_declarations(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "sample.hxe"
            manifest.write_bytes(pack_fixture(
                "hiewbie-extension 4\nkind=plugin\n"
                "id=sample\nname=Sample\nversion=1.0.0\n"
                "input=document\n"
                "command=one:-:One:First\n"
                "command=two:-:Two:Second\n",
            ))
            schema, fields = checker.fields(manifest)
        self.assertEqual(schema, 4)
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
        self.assertGreaterEqual(len(ids), 29)
        self.assertEqual(ids, sorted(checker.scenarios()))
        directory = (checker.ROOT / checker.INVENTORY).parent
        self.assertEqual(sorted(directory.glob("*/*.hxe")),
                         [directory / name / f"{name}.hxe" for name in ids])

    def test_an_extra_file_cannot_hide_behind_the_canonical_module(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            inventory = root / checker.INVENTORY
            plugin = inventory.parent / "sample"
            plugin.mkdir(parents=True)
            inventory.write_text(json.dumps({
                "schema": 1, "issue": 503, "plugins": [{"id": "sample"}],
            }), encoding="utf-8")
            # The extra file sorts first and used to disappear in the directory map.
            for name in ("extra.hxe", "sample.hxe"):
                (plugin / name).write_bytes(pack_fixture(
                    "hiewbie-extension 4\nkind=plugin\nid=sample\nname=Sample\nversion=1.0.0\n"
                ))
            for canonical in (True, False):
                if not canonical:
                    (plugin / "sample.hxe").unlink()
                errors = checker.validate(root, {"sample": sample_scenario})
                self.assertIn("sample: unexpected extra.hxe, expected sample.hxe", errors)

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

    def test_a_module_of_the_plugins_directory_is_compared_too(self):
        plugin = checker.ROOT / "examples/plugins/banked-map"
        recorded = json.loads((plugin / "native-demo.json").read_text(encoding="utf-8"))
        self.assertIn("nes-cartridge", recorded["modules"])
        # The same check over a copy whose NES plugin has another byte.
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name in ("examples/plugins", "plugins/nes-cartridge"):
                shutil.copytree(checker.ROOT / name, root / name)
            shutil.copytree(checker.ROOT / "scripts", root / "scripts")
            module = root / "plugins/nes-cartridge/nes-cartridge.hxe"
            module.write_bytes(module.read_bytes() + b"\0")
            errors = checker.validate(root, checker.scenarios())
            self.assertIn("banked-map: recorded nes-cartridge bytes are stale", errors)
            module.unlink()
            errors = checker.validate(root, checker.scenarios())
            self.assertIn("banked-map: recorded nes-cartridge has no file", errors)

    def test_checked_in_inventory_matches_the_modules_and_recordings(self):
        self.assertEqual(checker.validate(checker.ROOT, checker.scenarios()), [])


if __name__ == "__main__":
    unittest.main()
