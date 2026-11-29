"""Independent patch-format oracle fixtures; all source bytes are generated."""

from __future__ import annotations

import copy
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import patch_verify as verifier


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def patch_records(source: bytes, changes: list[tuple[int, int, bytes]]) -> tuple[list[dict], bytes]:
    """Construct expected output with ordinary Python slices, independently of Rust."""
    output = bytearray()
    records: list[dict] = []
    at = 0
    for offset, removed, inserted in changes:
        output.extend(source[at:offset])
        records.append({
            "type": "range", "source_offset": offset, "source_length": removed,
            "target_offset": len(output), "target_length": len(inserted),
            "source_sha256": sha(source[offset:offset + removed]),
        })
        for start in range(0, len(inserted), verifier.CHUNK_BYTES):
            records.append({
                "type": "data", "target_offset": len(output) + start,
                "hex": inserted[start:start + verifier.CHUNK_BYTES].hex(),
            })
        output.extend(inserted)
        at = offset + removed
    output.extend(source[at:])
    records.insert(0, {
        "type": "header", "format": "hiewbie-patch", "version": 1,
        "source_length": len(source), "target_length": len(output), "source_sha256": sha(source),
    })
    records.append({"type": "end", "ranges": len(changes), "target_sha256": sha(output)})
    return records, bytes(output)


class PatchVerificationTests(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        root = Path(self.directory.name)
        self.source = root / "source.bin"
        self.patch = root / "changes.hbp"
        self.output = root / "result.bin"

    def write(self, source: bytes, records: list[dict]) -> None:
        self.source.write_bytes(source)
        self.patch.write_text("".join(json.dumps(row) + "\n" for row in records), encoding="utf-8")

    def run_patch(self) -> dict:
        return verifier.apply_patch(self.source, self.patch, self.output)

    def assert_rejected(self, source: bytes, records: list[dict]) -> None:
        self.write(source, records)
        before = self.source.stat().st_mtime_ns
        with self.assertRaises(verifier.PatchError):
            self.run_patch()
        self.assertEqual(self.source.read_bytes(), source)
        self.assertEqual(self.source.stat().st_mtime_ns, before)
        self.assertFalse(self.output.exists())
        self.assertEqual(list(self.source.parent.glob(".hiewbie-patch-verify-*")), [])

    def test_single_byte_and_unchanged_source(self) -> None:
        source = bytes(range(256))
        records, expected = patch_records(source, [(42, 1, b"\xcc")])
        self.write(source, records)
        before = self.source.stat().st_mtime_ns
        result = self.run_patch()
        self.assertEqual(result, {"ranges": 1, "bytes": 256, "sha256": sha(expected)})
        self.assertEqual(self.output.read_bytes(), expected)
        self.assertEqual(self.source.read_bytes(), source)
        self.assertEqual(self.source.stat().st_mtime_ns, before)
        self.assertEqual(records[2]["hex"], "cc")

    def test_insert_delete_move_and_empty_documents(self) -> None:
        cases = [
            (b"abcdef", [(0, 0, b"XY"), (2, 2, b""), (6, 0, b"!")]),
            (b"abcdefgh", [(1, 3, b""), (8, 0, b"bcd")]),
            (b"abcdefgh", [(0, 0, b"efg"), (4, 3, b"")]),
            (b"abcdef", [(0, 6, b"")]),
            (b"", [(0, 0, b"data")]),
            (b"", []),
            (b"unchanged", []),
        ]
        for source, changes in cases:
            with self.subTest(source=source, changes=changes):
                records, expected = patch_records(source, changes)
                self.write(source, records)
                self.run_patch()
                self.assertEqual(self.output.read_bytes(), expected)
                self.output.unlink()

    def test_multichunk_replacement_is_streamed(self) -> None:
        source = bytes(range(256)) * 1537
        data = bytes(reversed(range(256))) * 1025
        records, expected = patch_records(source, [(3, 7, data)])
        self.write(source, records)
        self.run_patch()
        self.assertEqual(self.output.read_bytes(), expected)
        self.assertGreater(len(records), 6)

    def test_rejects_wrong_source_size_and_hash(self) -> None:
        records, _ = patch_records(b"original", [(1, 1, b"!")])
        self.assert_rejected(b"differen", records)
        self.assert_rejected(b"short", records)

    def test_rejects_bad_range_precondition_and_target_hash(self) -> None:
        records, _ = patch_records(b"abcdef", [(2, 1, b"!")])
        for row, field in [(1, "source_sha256"), (-1, "target_sha256")]:
            with self.subTest(field=field):
                invalid = copy.deepcopy(records)
                invalid[row][field] = "0" * 64
                self.assert_rejected(b"abcdef", invalid)

    def test_rejects_ambiguous_unbounded_or_unknown_schema(self) -> None:
        records, _ = patch_records(b"abcdef", [(2, 1, b"!")])
        mutations = [
            (0, "version", 2), (0, "version", True), (0, "source_length", -1),
            (0, "source_length", 1 << 64), (0, "target_length", 1.5),
            (0, "format", "other"), (0, "future", 1),
            (1, "target_offset", 3), (1, "source_offset", 9),
            (1, "source_length", 99), (1, "target_length", 0),
            (2, "target_offset", 3), (2, "hex", "gg"), (2, "hex", "a"),
            (2, "hex", ""), (2, "hex", "AA"), (2, "hex", "1122"),
            (-1, "ranges", 2), (-1, "target_sha256", "f" * 63),
        ]
        for row, field, value in mutations:
            with self.subTest(field=field, value=value):
                invalid = copy.deepcopy(records)
                invalid[row][field] = value
                self.assert_rejected(b"abcdef", invalid)

    def test_rejects_missing_footer_extra_records_and_duplicate_keys(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.assert_rejected(b"abc", records[:-1])
        self.assert_rejected(b"abc", records + [records[-1]])
        self.write(b"abc", records)
        data = self.patch.read_text()
        self.patch.write_text(data.replace('"version": 1', '"version": 1, "version": 1'))
        with self.assertRaisesRegex(verifier.PatchError, "duplicate"):
            self.run_patch()
        self.assertFalse(self.output.exists())

    def test_rejects_oversized_line_and_chunk(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        records[2]["hex"] = "aa" * (verifier.CHUNK_BYTES + 1)
        self.assert_rejected(b"abc", records)
        self.patch.write_bytes(b" " * (verifier.MAX_LINE_BYTES + 1) + b"\n")
        with self.assertRaisesRegex(verifier.PatchError, "oversized"):
            self.run_patch()

    def test_oversized_json_integer_is_a_normal_validation_error(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        data = self.patch.read_text().replace('"version": 1', '"version": ' + "9" * 5000)
        self.patch.write_text(data)
        with self.assertRaises(verifier.PatchError):
            self.run_patch()
        self.assertFalse(self.output.exists())

    def test_rejects_overlapping_ranges(self) -> None:
        records, _ = patch_records(b"abcdef", [(1, 2, b"X"), (4, 1, b"Y")])
        records[3]["source_offset"] = 2
        self.assert_rejected(b"abcdef", records)

    def test_existing_destination_and_source_alias_remain_unchanged(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        self.output.write_bytes(b"keep")
        with self.assertRaises(verifier.PatchError):
            self.run_patch()
        self.assertEqual(self.output.read_bytes(), b"keep")
        with self.assertRaises(verifier.PatchError):
            verifier.apply_patch(self.source, self.patch, self.source)
        self.assertEqual(self.source.read_bytes(), b"abc")

    def test_racing_destination_is_not_overwritten_and_stage_is_removed(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        original_link = os.link

        def raced_link(source, destination):
            Path(destination).write_bytes(b"concurrent")
            return original_link(source, destination)

        with patch.object(verifier.os, "link", raced_link):
            with self.assertRaises(FileExistsError):
                self.run_patch()
        self.assertEqual(self.output.read_bytes(), b"concurrent")
        self.assertEqual(list(self.source.parent.glob(".hiewbie-patch-verify-*")), [])

    def test_source_change_after_initial_hash_is_rejected(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        original_reconstruct = verifier._reconstruct

        def changed_source(*args):
            self.source.write_bytes(b"xyz")
            return original_reconstruct(*args)

        with patch.object(verifier, "_reconstruct", changed_source):
            with self.assertRaises(verifier.PatchError):
                self.run_patch()
        self.assertEqual(self.source.read_bytes(), b"xyz")
        self.assertFalse(self.output.exists())
        self.assertEqual(list(self.source.parent.glob(".hiewbie-patch-verify-*")), [])

    def test_range_budget_is_enforced_before_publication(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        with patch.object(verifier, "MAX_RANGES", 0):
            self.assert_rejected(b"abc", records)

    @unittest.skipUnless(os.name == "posix", "open-file replacement is Unix-specific")
    def test_substituted_staging_file_is_not_published(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        original_fsync = os.fsync

        def replaced_stage(descriptor):
            original_fsync(descriptor)
            [staging] = self.source.parent.glob(".hiewbie-patch-verify-*")
            staging.unlink()
            staging.write_bytes(b"unverified")

        with patch.object(verifier.os, "fsync", replaced_stage):
            with self.assertRaisesRegex(verifier.PatchError, "temporary output"):
                self.run_patch()
        self.assertFalse(self.output.exists())
        self.assertEqual(list(self.source.parent.glob(".hiewbie-patch-verify-*")), [])

    def test_changed_patch_input_is_not_published(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        original_fsync = os.fsync

        def changed_patch(descriptor):
            original_fsync(descriptor)
            with self.patch.open("ab") as changed:
                changed.write(b"{}\n")

        with patch.object(verifier.os, "fsync", changed_patch):
            with self.assertRaisesRegex(verifier.PatchError, "patch changed"):
                self.run_patch()
        self.assertFalse(self.output.exists())

    def test_modified_staging_bytes_are_not_published(self) -> None:
        records, _ = patch_records(b"abc", [(0, 1, b"!")])
        self.write(b"abc", records)
        original_fsync = os.fsync

        def modified_stage(descriptor):
            original_fsync(descriptor)
            [staging] = self.source.parent.glob(".hiewbie-patch-verify-*")
            staging.write_bytes(b"unverified")

        with patch.object(verifier.os, "fsync", modified_stage):
            with self.assertRaisesRegex(verifier.PatchError, "temporary output bytes"):
                self.run_patch()
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
