"""Independent expectations must catch wrong behavior, even for the right DLL."""

from __future__ import annotations

import base64
import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest import mock

import hem_catalog_cases as cases
import hem_corpus_run as run


class CatalogTests(unittest.TestCase):
    def oracle(self, name):
        case = cases.CASES[name]
        ref = json.loads((cases.EVIDENCE / "windows-helper-reference.json").read_text(encoding="utf-8"))
        return case, next(row["report"] for row in ref["scenarios"] if row["name"] == case.oracle)

    def verify(self, case, report, copy=None, text=None, source_sha=None):
        digest = source_sha or hashlib.sha256(cases.INPUTS[case.input_name]).hexdigest()
        return [name for name, ok, _detail in cases.observations(case, report, copy, digest, text) if not ok]

    def test_checked_against_native_and_licensed_references(self):
        for name in ("hiew-sub-block", "hiew-add-block"):
            case, report = self.oracle(name)
            with self.subTest(case=name):
                output = cases.arithmetic_bytes(case)
                self.assertEqual(self.verify(case, report, output), [])
                for index in (0x0F, 0x10, 0x1F, 0x20):
                    wrong = bytearray(output)
                    wrong[index] ^= 1
                    self.assertIn("full output including unmarked bytes", self.verify(case, report, wrong))
                self.assertIn("source unchanged", self.verify(case, report, output, source_sha="bad"))
                self.assertTrue(self.verify(case, dict(report, proposed_edit=None), output))

    def test_rotating_mask_wraps_in_either_direction(self):
        add = cases.arithmetic_bytes(cases.CASES["hiew-add-block-rotate"])
        sub = cases.arithmetic_bytes(cases.CASES["hiew-sub-block-rotate"])
        self.assertEqual(add[16:20], bytes.fromhex("09 12 8D 0C"))
        self.assertEqual(sub[16:20], bytes.fromhex("17 10 97 1A"))
        self.assertEqual(add[:16] + add[32:], cases.DATA[:16] + cases.DATA[32:])

    def test_cancel_and_denial_require_exact_outcomes(self):
        _case, report = self.oracle("hiew-add-block")
        for suffix in ("cancel", "read-only", "noop"):
            case = cases.CASES[f"hiew-add-block-{suffix}"]
            self.assertTrue(self.verify(case, report))
            self.assertTrue(self.verify(case, dict(report, proposed_edit=None, result=-1)))

    def test_filewalker_follows_the_archive_and_the_marker_manifest(self):
        case, report = self.oracle("hiew-filewalker-zip")
        self.assertEqual(self.verify(case, report), [])
        self.assertIn("navigation", self.verify(case, dict(report, set_offset="81")))
        report["exchanges"][0]["text"].pop()
        self.assertTrue(self.verify(case, report))
        jpg = cases.jpeg_input()
        self.assertEqual(cases.INPUTS["short.jpg"], jpg[:9])
        for offset, _name, marker, size in cases.JPEG_MARKERS:
            self.assertEqual(jpg[offset:offset + 2], bytes([255, marker]))
            if size:
                self.assertEqual(struct.unpack_from(">H", jpg, offset + 2)[0], size)

    def test_full_base64_and_clipboard_observability(self):
        _case, report = self.oracle("dosprog-base64-block")
        for case in cases.base64_cases():
            start, end = (int(value, 16) for value in case.block.split(":"))
            expected = base64.b64encode(cases.DATA[start:end]).decode("ascii")
            with self.subTest(case=case.name):
                self.assertEqual(self.verify(case, report, text=expected), [])
                for invalid in ("", expected[:-1], expected + "\n", expected + "="):
                    self.assertIn("complete clipboard text", self.verify(case, report, text=invalid))
                checks = cases.observations(case, report, None, hashlib.sha256(cases.DATA).hexdigest(),
                                            None, can_observe=False)
                self.assertIsNone(checks[-1][1])

    def test_both_target_binaries_must_match_the_recorded_mac_architecture(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            editor, helper = folder / "hiewbie", folder / "hiewbie-hem-portable-host"
            editor.write_bytes(b"editor")
            helper.write_bytes(b"helper")
            with (mock.patch.object(run.sys, "platform", "darwin"),
                  mock.patch.object(run.os, "uname", return_value=mock.Mock(machine="x86_64"), create=True),
                  mock.patch.object(run.subprocess, "check_output") as archs):
                with self.assertRaisesRegex(SystemExit, "translated Python"):
                    run.local_programs("macos-arm64", editor, helper)
                archs.side_effect = ("x86_64", "arm64")
                with self.assertRaisesRegex(SystemExit, "helper|portable-host"):
                    run.local_programs("macos-x86_64", editor, helper)
                archs.side_effect = ("x86_64", "x86_64")
                self.assertEqual(run.local_programs("macos-x86_64", editor, helper), {
                    editor.name: hashlib.sha256(b"editor").hexdigest(),
                    helper.name: hashlib.sha256(b"helper").hexdigest(),
                })
