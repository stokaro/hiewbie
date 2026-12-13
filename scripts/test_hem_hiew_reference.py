"""Checks of the HIEW comparison plan and reduction; all inputs are generated."""

from __future__ import annotations

import json
import struct
import unittest
from pathlib import Path

import hem_hiew_reference as reference

ROOT = Path(__file__).resolve().parent.parent
HELPER_RECORD = ROOT / "docs/evidence/hem/windows-helper-reference.json"
HIEW_RECORD = ROOT / "docs/evidence/hem/windows-hiew-comparison.json"


def scenario(arguments: list[str], exchanges: list[dict]) -> dict:
    return {"name": "probe", "input": "data.bin", "arguments": arguments,
            "report": {"exchanges": exchanges}}


def pe_image(base: int, sections: list[tuple[int, int, int]]) -> bytes:
    """A PE32 header with sections of (virtual address, raw size, raw offset)."""
    header = 0x80
    optional_size = 0xE0
    data = bytearray(0x400)
    struct.pack_into("<I", data, 0x3C, header)
    data[header:header + 4] = b"PE\0\0"
    struct.pack_into("<HH12xH", data, header + 4, 0x14C, len(sections), optional_size)
    struct.pack_into("<H", data, header + 24, 0x10B)
    struct.pack_into("<I", data, header + 24 + 28, base)
    table = header + 24 + optional_size
    for index, (virtual, raw_size, raw) in enumerate(sections):
        struct.pack_into("<4I", data, table + index * 40 + 8, raw_size, virtual, raw_size, raw)
    return bytes(data)


class PlanTests(unittest.TestCase):
    def test_the_cursor_returns_to_the_start_of_the_marked_block(self) -> None:
        mode, keys = reference.plan(scenario(
            ["--mode", "hex", "--extension-block", "10:20", "--hem-answer", "hex:ff"],
            [{"service": "GetStringDual", "answer": "hex:ff", "text": ["00"]}]))
        self.assertEqual(mode, "Hex")
        self.assertEqual(keys, ["F5", "1", "0", "Enter", "Multiply", "F5", "1", "F", "Enter", "Multiply",
                                "F5", "1", "0", "Enter", "F11", "Enter", "Tab", "F", "F", "Enter"])

    def test_menu_items_count_from_the_top(self) -> None:
        _, keys = reference.plan(scenario(["--mode", "code", "--offset", "500", "--hem-answer", "3"],
                                          [{"service": "Menu", "answer": "3"}]))
        self.assertEqual(keys, ["F5", "5", "0", "0", "Enter", "F11", "Enter", "Home", "Down", "Down", "Enter"])

    def test_a_break_answer_presses_escape_before_the_next_question(self) -> None:
        _, keys = reference.plan(scenario(
            ["--hem-answer", "6", "--hem-answer", "Break", "--hem-answer", "F2"],
            [{"service": "Menu", "answer": "6"}, {"service": "Menu", "answer": "F2"}]))
        self.assertEqual(keys[-3:], ["Enter", "Escape", "F2"])

    def test_text_answers_name_the_scenario_folder(self) -> None:
        _, keys = reference.plan(scenario(
            ["--hem-answer", "text:C:\\probe\\orig.bin", "--hem-answer", "text:same"],
            [{"service": "GetString", "answer": "text:C:\\probe\\orig.bin", "text": [""]},
             {"service": "GetString", "answer": "text:same", "text": ["same"]}]))
        self.assertEqual(keys[-3:], ["Text={work}orig.bin", "Enter", "Enter"])

    def test_an_answer_without_keys_stops_the_kit(self) -> None:
        with self.assertRaises(SystemExit):
            reference.plan(scenario([], [{"service": "Window", "answer": "click"}]))


class ReductionTests(unittest.TestCase):
    def test_the_scenario_folder_reads_as_the_helper_folder(self) -> None:
        self.assertEqual(reference.as_helper("File: c:\\HEMCMP\\work\\x\\data.bin", "C:\\hemcmp\\work\\x\\"),
                         "File: C:\\probe\\data.bin")

    def test_header_addresses_tell_local_from_file_offsets(self) -> None:
        self.assertEqual(reference.header_offset("  pe.exe  FRO  .0040100F\u2502Hiew\nrest"), ("40100F", True))
        self.assertEqual(reference.header_offset("  data.bin FRO  00000042\u2502Hiew"), ("42", False))
        self.assertIsNone(reference.header_offset("no address"))

    def test_a_file_offset_maps_through_its_section(self) -> None:
        image = pe_image(0x400000, [(0x1000, 0x200, 0x400), (0x3000, 0x100, 0x600)])
        self.assertEqual(reference.pe_address(image, 0x40F), 0x40100F)
        self.assertEqual(reference.pe_address(image, 0x610), 0x403010)
        self.assertIsNone(reference.pe_address(image, 0x10))
        self.assertIsNone(reference.pe_address(b"MZ", 0))

    def test_short_texts_and_texts_past_the_frame(self) -> None:
        screens = ["\u2551 Set cursor to  END  of the block   \u2551"]
        self.assertTrue(reference.visible("Set cursor to  END  of the block", screens))
        self.assertTrue(reference.visible("   ", screens))
        self.assertFalse(reference.visible("Calculate sum", screens))


class RecordTests(unittest.TestCase):
    def test_the_record_replays_the_helper_record(self) -> None:
        helper = json.loads(HELPER_RECORD.read_text(encoding="utf-8"))
        hiew = json.loads(HIEW_RECORD.read_text(encoding="utf-8"))
        scenarios = {entry["name"]: entry for entry in helper["scenarios"]}
        self.assertEqual([entry["name"] for entry in hiew["scenarios"]], reference.SCENARIOS)
        for entry in hiew["scenarios"]:
            mode, keys = reference.plan(scenarios[entry["name"]])
            self.assertEqual((entry["start_mode"], entry["keys"]), (mode, keys), entry["name"])
            self.assertEqual(entry["input"], scenarios[entry["name"]]["input"], entry["name"])


if __name__ == "__main__":
    unittest.main()
