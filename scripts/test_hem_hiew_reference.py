"""Checks of the HIEW comparison plan and reduction; all inputs are generated."""

from __future__ import annotations

import json
import struct
import unittest
from pathlib import Path

import hem_hiew_reference as reference
import hem_windows_reference as kit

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
    def test_mbytes2_plan_captures_clipboard_before_hiew_exits(self) -> None:
        candidate = scenario(["--mode", "hex"], [])
        candidate["name"] = "mbytes2"
        self.assertIn("clipboard", reference.extras(candidate))
        candidate["name"] = "another-module"
        self.assertNotIn("clipboard", reference.extras(candidate))

    def test_driver_passes_the_ini_switch_without_literal_quotes(self) -> None:
        # ConPTY preserves the argv boundary. Literal quotes made HIEW try to
        # open the INI as a document instead of loading the selected fixture.
        self.assertIn("'-Arguments', ('/INI=' + $ini)", reference.DRIVE_SCRIPT)
        self.assertNotIn("'\"/INI=' + $ini + '\"'", reference.DRIVE_SCRIPT)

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


class GeneratedPeTests(unittest.TestCase):
    """The PE32 input that the reference kit generates for both records."""

    def setUp(self) -> None:
        self.pe = kit.pe_input()
        self.header = int.from_bytes(self.pe[0x3C:0x40], "little")

    def sections(self) -> list[tuple[bytes, int, int, int, int]]:
        count = int.from_bytes(self.pe[self.header + 6:self.header + 8], "little")
        table = self.header + 24 + int.from_bytes(self.pe[self.header + 20:self.header + 22], "little")
        return [struct.unpack_from("<8sIIII", self.pe, table + 40 * index) for index in range(count)]

    def offset(self, rva: int) -> int:
        for _, size, address, raw_size, raw in self.sections():
            if address <= rva < address + max(size, raw_size):
                return raw + rva - address
        raise AssertionError(f"RVA {rva:X} is in no section")

    def test_the_input_is_the_same_on_every_run(self) -> None:
        self.assertEqual(self.pe, kit.pe_input())
        self.assertEqual(len(self.pe), 0xE00)
        self.assertEqual(self.pe[self.header:self.header + 4], b"PE\0\0")

    def test_scenario_offsets_fall_where_they_name(self) -> None:
        text = self.sections()[0]
        self.assertEqual((text[0].rstrip(b"\0"), text[4]), (b".text", 0x400))
        # Sample3's block and PeEntryPointHere's cursor are code of .text.
        self.assertTrue(0x500 < text[4] + text[1])
        self.assertEqual(self.pe[0x400:0x403], b"\x55\x8B\xEC")
        self.assertEqual(self.pe[0x500:0x503], b"\x55\x8B\xEC")
        # PE_TAIL's offset is past the virtual size and inside the raw data.
        tail = int(kit.pe_tail(self.pe), 16)
        self.assertTrue(text[4] + text[1] < tail < text[4] + text[3])

    def test_imports_relocations_and_runs_of_int3_are_real(self) -> None:
        optional = self.header + 24
        directories = optional + 96
        imports, _ = struct.unpack_from("<II", self.pe, directories + 8)
        lookup, _, _, name, first = struct.unpack_from("<IIIII", self.pe, self.offset(imports))
        library = self.pe[self.offset(name):].split(b"\0", 1)[0]
        self.assertEqual(library, b"KERNEL32.dll")
        names = []
        for table in (lookup, first):
            position = self.offset(table)
            found = []
            while entry := int.from_bytes(self.pe[position:position + 4], "little"):
                found.append(self.pe[self.offset(entry) + 2:].split(b"\0", 1)[0])
                position += 4
            names.append(found)
        self.assertEqual(names, [list(kit.PE_IMPORTS)] * 2)
        relocations, size = struct.unpack_from("<II", self.pe, directories + 5 * 8)
        position, end, targets = self.offset(relocations), self.offset(relocations) + size, []
        while position < end:
            page, length = struct.unpack_from("<II", self.pe, position)
            for index in range(8, length, 2):
                entry = int.from_bytes(self.pe[position + index:position + index + 2], "little")
                if entry >> 12 == 3:
                    value = int.from_bytes(self.pe[self.offset(page + (entry & 0xFFF)):][:4], "little")
                    targets.append(value - kit.PE_BASE)
            position += length
        self.assertEqual(len(targets), 7)
        for target in targets:
            self.offset(target)
        # Separate runs give the forward, next and backward searches a match each.
        self.assertGreaterEqual(len([run for run in self.pe[0x400:0x700].split(b"\xCC" * 4) if run]), 3)

    def test_the_checksum_variant_differs_only_in_the_checksum(self) -> None:
        changed = kit.with_checksum(self.pe)
        field = self.header + 24 + 64
        self.assertEqual(int.from_bytes(changed[field:field + 4], "little"), len(self.pe) + 0x1234)
        self.assertEqual(changed[:field] + changed[field + 4:], self.pe[:field] + self.pe[field + 4:])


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

    def test_the_record_opened_the_inputs_of_the_helper_record(self) -> None:
        # The inputs are generated, so a rebuilt helper keeps them. Only a change
        # of a generator makes this fail, and then HIEW has to run again.
        helper = json.loads(HELPER_RECORD.read_text(encoding="utf-8"))
        hiew = json.loads(HIEW_RECORD.read_text(encoding="utf-8"))
        used = {entry["input"] for entry in hiew["scenarios"]}
        self.assertEqual(set(hiew["inputs"]), used)
        for name, digest in hiew["inputs"].items():
            self.assertEqual(digest, helper["inputs"][name]["sha256"], name)
        self.assertEqual(helper["inputs"]["pe.exe"]["sha256"], reference.sha256(kit.pe_input()))


if __name__ == "__main__":
    unittest.main()
