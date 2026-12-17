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

    def test_catalog_c_source_checks_all_text_and_rejects_another_artifact(self):
        case, report = self.oracle("hiew-mbytes2csrc-byte")
        text = ("#define MB_BUF_SIZE 0x10\r\nunsigned char  marked_bytes[MB_BUF_SIZE] = {\r\n"
                "  0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, \r\n"
                "  0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F\r\n};\r\n")
        self.assertEqual(self.verify(case, report, text=text), [])
        for bad in (text.rstrip(), text.replace("\r\n", "\n"), text.replace("0x1F", "0x20"), None):
            self.assertIn("complete C source or no publication", self.verify(case, report, text=bad))
        wrong = dict(report, module={"sha256": "0" * 64})
        self.assertIn("pinned original", self.verify(case, wrong, text=text))
        self.assertIn("0xFF00, 0x0302", cases.c_array(bytes.fromhex("00FF0203"), "2"))
        self.assertIn("0x0302FF00", cases.c_array(bytes.fromhex("00FF0203"), "3"))
        with self.assertRaises(ValueError):
            cases.c_array(b"123", "2")

    def test_catalog_c_source_cancel_cannot_publish_or_mask_another_failure(self):
        _, report = self.oracle("hiew-mbytes2csrc-byte")
        case = cases.CASES["hiew-mbytes2csrc-cancel"]
        report.update(result=-1, error="the module reported an error (-1)")
        report["exchanges"][0].update(answer="Esc", result=0)
        self.assertEqual(self.verify(case, report), [])
        self.assertTrue(self.verify(case, report, text="stale"))
        self.assertTrue(self.verify(case, dict(report, result=-17)))
        self.assertTrue(self.verify(case, dict(report, error=None)))

    def test_checksum_adjustment_matches_the_licensed_bytes_and_rejects_other_edits(self):
        case, native = self.oracle("hiew-checksumadjust")
        before = cases.INPUTS[case.input_name]
        copy = bytearray(before)
        copy[0x88:0x8B] = bytes.fromhex("ED8F5D")
        copy = bytes(copy)
        hiew = json.loads((cases.EVIDENCE / "windows-hiew-comparison.json").read_text(encoding="utf-8"))
        licensed = next(row for row in hiew["scenarios"] if row["name"] == case.oracle)
        self.assertEqual(hashlib.sha256(copy).hexdigest(), licensed["input_after"]["sha256"])
        edit = cases.checksum_adjusted(before, copy)
        report = dict(native, file_changed=None, proposed_edit=edit)
        self.assertEqual(edit["summary"], "-3 +3 bytes in 1 range, 00000088-0000008A")
        self.assertEqual(self.verify(case, report, copy), [])
        outside = bytearray(copy)
        outside[0x87] ^= 1
        self.assertIsNone(cases.checksum_adjusted(before, bytes(outside)))
        stamp = bytearray(copy)
        stamp[0x8B] ^= 1
        self.assertIsNone(cases.checksum_adjusted(before, bytes(stamp)))
        failed = "only TimeDateStamp changes and the CheckSum matches"
        self.assertIn(failed, self.verify(case, report, bytes(stamp)))
        self.assertIn(failed, self.verify(case, dict(report, proposed_edit=None), copy))
        self.assertIn("no external effects", self.verify(case, dict(report, file_changed=True), copy))
        cancel = cases.CASES["hiew-checksumadjust-cancel"]
        dismissed = dict(report, result=111, reload=None, proposed_edit=None,
                         exchanges=[dict(native["exchanges"][0], answer="Esc", result=0)])
        self.assertEqual(self.verify(cancel, dismissed), [])
        self.assertIn("module result", self.verify(cancel, dict(dismissed, result=119)))

    def test_library_rows_lead_to_the_symbol_code_and_nowhere_else(self):
        case, report = self.oracle("hiew-libview")
        self.assertEqual(cases.library_rows(cases.INPUTS["probe.lib"]),
                         [("_hiewbie_library_probe", 0x150), ("_probe", 0x150)])
        self.assertEqual(self.verify(case, report), [])
        self.assertIn("navigation", self.verify(case, dict(report, set_offset="D8")))
        self.assertIn("no external effects", self.verify(case, dict(report, set_mode="hex")))
        rows = [dict(report["exchanges"][0], text=["    0 00000150 CODE  _probe"])]
        self.assertIn("public symbols and code offsets", self.verify(case, dict(report, exchanges=rows)))
        cancel = cases.CASES["hiew-libview-cancel"]
        dismissed = dict(report, set_offset=None, set_mode=None,
                         exchanges=[dict(report["exchanges"][0], answer="Esc", result=0)])
        self.assertEqual(self.verify(cancel, dismissed), [])
        self.assertIn("navigation", self.verify(cancel, dict(dismissed, set_offset="150", set_mode="code")))
        invalid = cases.CASES["hiew-libview-invalid"]
        refusal = {"service": "Message", "title": "LibView Error", "text": ["This is not a valid LIB file"],
                   "answer": "Esc", "result": 27}
        quiet = dict(report, set_offset=None, set_mode=None, exchanges=[refusal])
        self.assertFalse(cases.is_library(cases.INPUTS["data.bin"]))
        self.assertEqual(self.verify(invalid, quiet), [])
        self.assertIn("refusal of input that is not a library",
                      self.verify(invalid, dict(quiet, exchanges=[dict(refusal, title="")])))
        self.assertIn("navigation", self.verify(invalid, dict(quiet, set_offset="150", set_mode="code")))

    def test_boot_catalog_rows_and_refusals_come_from_the_image(self):
        case, report = self.oracle("hiew-eltorito")
        self.assertEqual(self.verify(case, report), [])
        self.assertIn("navigation", self.verify(case, dict(report, set_offset="A000")))
        record = cases.CASES["hiew-eltorito-record"]
        exchange = dict(report["exchanges"][0], answer="1", result=1)
        self.assertEqual(self.verify(record, dict(report, set_offset="8800", set_mode="hex",
                                                  exchanges=[exchange])), [])
        refusal = {"service": "Message", "title": "", "text": ["No bootable disk"], "answer": "Esc", "result": 27}
        for name in ("hiew-eltorito-plain", "hiew-eltorito-invalid"):
            plain = cases.CASES[name]
            quiet = dict(report, set_offset=None, set_mode=None, exchanges=[refusal])
            self.assertEqual(self.verify(plain, quiet), [], name)
            self.assertIn("boot catalog or refusal", self.verify(plain, dict(quiet, exchanges=report["exchanges"])))
        self.assertIsNone(cases.eltorito_menu(cases.INPUTS["plain.iso"]))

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
