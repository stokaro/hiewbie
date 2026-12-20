#!/usr/bin/env python3
"""Offline tests for portable HEM qualification trace comparison."""

from __future__ import annotations

import json
import re
import sys
import tomllib
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_hem_qualification_trace as check  # noqa: E402


class TraceTests(unittest.TestCase):
    def setUp(self):
        self.record = {
            "engine": {"revision": "abc"},
            "profiles": {"p": {"trace": ["hem\tm.hem\texecution\tGetData"]}},
        }

    def test_an_exact_trace_passes(self):
        self.assertEqual(
            check.compare(self.record, "p", ["hem\tm.hem\texecution\tGetData"], "abc"),
            [],
        )

    def test_a_new_safe_call_is_drift_not_a_runtime_denial(self):
        problems = check.compare(
            self.record,
            "p",
            ["hem\tm.hem\texecution\tGetData", "hem\tm.hem\texecution\tNames"],
            "abc",
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("newly reached operations", problems[0])
        self.assertIn("Names", problems[0])

    def test_an_engine_pin_change_demands_replay(self):
        problems = check.compare(self.record, "p", ["hem\tm.hem\texecution\tGetData"], "def")
        self.assertEqual(len(problems), 1)
        self.assertIn("replay every qualified profile", problems[0])

    def test_profile_and_artifact_counts_match_the_qualification_record(self):
        docs = check.ROOT / "docs"
        path = "evidence/hem/portable-qualified-traces.json"
        profiles = json.loads((docs / path).read_text(encoding="utf-8"))["profiles"]
        artifacts = {a["sha256"] for p in profiles.values() for a in p["artifacts"]}
        self.assertTrue(profiles and artifacts)
        label = f"{len(profiles)} profiles covering {len(artifacts)} artifacts"
        for document in ("compatibility.md", "compatibility-status.md", "capabilities.md",
                         "adr/0011-portable-hem-runtime.md"):
            with self.subTest(document=document):
                text = (docs / document).read_text(encoding="utf-8")
                link = "../" + path if document.startswith("adr/") else path
                self.assertTrue(f"[{label}]({link})" in text, label)

    def test_selected_engine_matches_the_lockfile_trace_and_source_review(self):
        root = check.ROOT
        revision = check.engine_revision()
        self.assertRegex(revision, r"^[0-9a-f]{40}$")
        manifest = root / "crates/hiewbie-hem-portable/Cargo.toml"
        engine = tomllib.loads(manifest.read_text(encoding="utf-8"))["dependencies"]["retrowin32"]
        self.assertEqual(engine["rev"], revision)
        traces = root / "docs/evidence/hem/portable-qualified-traces.json"
        self.assertEqual(json.loads(traces.read_text(encoding="utf-8"))["engine"]["revision"], revision)
        for path in ("dependencies.md", "adr/0011-portable-hem-runtime.md"):
            with self.subTest(path=path):
                self.assertIn(f"`{revision}`", (root / "docs" / path).read_text(encoding="utf-8"))
        review = (root / "docs/references-and-reuse.md").read_text(encoding="utf-8")
        pins = re.findall(r"retrowin32 fork at `([^`]+)`\]\(([^)]+)\)", review)
        self.assertEqual(pins, [(revision[:8], f"{engine['git']}/tree/{revision}")])
        dependencies = (root / "docs/dependencies.md").read_text(encoding="utf-8")
        for notice in ("LICENSE", "NOTICE-HIEWBIE.md"):
            self.assertIn(f"({engine['git']}/blob/{revision}/{notice})", dependencies)


if __name__ == "__main__":
    unittest.main()
