"""Prevent missing or self-fulfilling UX-OPS-04 expectations."""

import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import p0_replay as replay


class SharedCases(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name) / "p0"
        self.cases = replay.materialize(self.directory)

    def test_removing_a_redundant_fixture_loses_coverage(self):
        for name in ("cp866", "section", "pe64", "reverse", "all", "history"):
            with self.subTest(name=name), self.assertRaises(SystemExit):
                replay.validate([case for case in self.cases if case["name"] != name])

    def test_dropping_an_id_or_save_and_duplicating_a_name_are_errors(self):
        for key, value in (("scenarios", ["UX-EDIT-03"]), ("save", False), ("reopen", False),
                           ("name", "restore"), ("check_read_only", False)):
            cases = copy.deepcopy(self.cases)
            cases[0][key] = value
            with self.subTest(key=key), self.assertRaises(SystemExit):
                replay.validate(cases)

    def test_only_saved_images_differ_from_their_sources(self):
        for case in self.cases:
            name = case["name"]
            source = (self.directory / f"{name}.bin").read_bytes()
            expected = (self.directory / f"{name}.out").read_bytes()
            self.assertEqual(len(expected), len(source), name)
            self.assertEqual(source != expected, case.get("save", False), name)
            if "pattern" in case:
                hits = [i for i in range(len(source)) if source.startswith(bytes(case["pattern"]), i)]
                self.assertEqual(hits, case["hits"], name)
                self.assertGreaterEqual(len(hits), 2)
            else:
                script = json.loads((self.directory / f"{name}.json").read_text())
                self.assertEqual(len(script["commands"]), case["commands"], name)
                self.assertEqual(script["inspect"], {"offset": 0, "length": len(source)}, name)

    def test_headless_checks_each_result_and_the_input_file(self):
        case = next(case for case in self.cases if case["name"] == "history")
        expected = (self.directory / "history.out").read_bytes()
        good = dict(mode="Hex", cursor="35", generation="4", length="48", editing=True,
                    dirty=True, commands_run=8, bytes=list(expected))
        with patch.object(replay.subprocess, "check_output", return_value=json.dumps(good)) as run:
            replay.headless(Path("editor"), self.directory, case)
            for key in good:
                run.return_value = json.dumps({**good, key: None})
                with self.subTest(key=key), self.assertRaisesRegex(SystemExit, key):
                    replay.headless(Path("editor"), self.directory, case)

            def modify_source(*args, **kwargs):
                (self.directory / "history.bin").write_bytes(expected)
                return json.dumps(good)

            run.side_effect = modify_source
            with self.assertRaisesRegex(SystemExit, "modified the input"):
                replay.headless(Path("editor"), self.directory, case)
