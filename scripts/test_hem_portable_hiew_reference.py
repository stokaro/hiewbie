import json
import base64
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_portable_hiew_reference as oracle


class PortableHiewReferenceTests(unittest.TestCase):
    def test_block_marks_inclusive_range_and_returns_to_start(self):
        self.assertEqual(
            oracle.block(0x10, 0x1F),
            ("F5", "1", "0", "Enter", "Multiply", "F5", "1", "F", "Enter", "Multiply",
             "F5", "1", "0", "Enter"),
        )

    def test_top_address_uses_last_local_header(self):
        self.assertEqual(
            oracle.top_address(["no address", "▲ pe.exe  PE .00400080│Hiew 8.63\nbody"]),
            "400080",
        )

    def test_c_bytes_ignores_declaration_and_braces(self):
        self.assertEqual(oracle.c_bytes("unsigned char x[] = { 0x00, 0x7f, 0xFF };"), b"\x00\x7f\xff")

    def test_clipboard_text_prefers_the_raw_legacy_format(self):
        raw = base64.b64encode(b"{ 0x00, 0x01 }\0ignored").decode()
        self.assertEqual(oracle.clipboard_text({"clipboard": "", "clipboard_format": 1,
                                                "clipboard_base64": raw}), "{ 0x00, 0x01 }")

    def test_md5_result_needs_the_reference_screen_and_unchanged_input(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            digest = "1BF42E241816BA29FF5F307BB1BC1D16"
            (root / "frames.json").write_text(json.dumps({"frames": [{"screen": digest}]}))
            entry = {
                "name": "bl-md5",
                "status": "ok",
                "input": "data.bin",
                "input_before": oracle.sha256(oracle.DATA),
                "input_after": oracle.sha256(oracle.DATA),
                "frames": "frames.json",
            }
            self.assertTrue(oracle.result(entry, root)["matches"])

    def test_pe_ovl_reference_requires_exact_goto_export_and_strip(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "frames.json").write_text(json.dumps({
                "frames": [{"screen": "Header\n 00000E00: 68 69 65 77\n"}]
            }))
            base = {
                "status": "ok",
                "input": "pe-ovl.exe",
                "input_before": oracle.sha256(oracle.INPUTS["pe-ovl.exe"]),
                "frames": "frames.json",
            }
            goto = {**base, "name": "pe-ovl-goto", "size_after": len(oracle.INPUTS["pe-ovl.exe"]),
                    "input_after": base["input_before"]}
            self.assertTrue(oracle.result(goto, root)["matches"])
            save = {**goto, "name": "pe-ovl-save", "saved_size": len(oracle.OVERLAY),
                    "saved_sha256": oracle.sha256(oracle.OVERLAY)}
            self.assertTrue(oracle.result(save, root)["matches"])
            self.assertFalse(oracle.result({**save, "saved_size": 0}, root)["matches"])
            strip = {**base, "name": "pe-ovl-strip", "size_after": len(oracle.PE),
                     "input_after": oracle.sha256(oracle.PE)}
            self.assertTrue(oracle.result(strip, root)["matches"])
            self.assertFalse(oracle.result({**strip, "input_after": base["input_before"]}, root)["matches"])

    def test_pe_rwe_reference_requires_the_four_expected_flag_bytes(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "frames.json").write_text(json.dumps({"frames": [
                {"screen": "PE_RWE.HEM v.1.0 (c).SVD.\nset all PE sections for r/w/e"},
                {"screen": "All Ok\nAll PE sections corrected for r/w/e"},
            ]}))
            expected = bytearray(oracle.PE)
            changes = []
            for section in range(4):
                at = 0x19F + 40 * section
                changes.append({"offset": f"{at:X}", "before": f"{expected[at]:02X}",
                                "after": "FF"})
                expected[at] = 0xFF
            entry = {
                "name": "pe-rwe", "status": "ok", "input": "pe.exe",
                "input_before": oracle.sha256(oracle.PE),
                "input_after": oracle.sha256(expected),
                "changed": changes, "frames": "frames.json",
            }
            self.assertTrue(oracle.result(entry, root)["matches"])
            self.assertFalse(oracle.result({**entry, "changed": changes[:-1]}, root)["matches"])
            (root / "frames.json").write_text(json.dumps({"frames": []}))
            self.assertFalse(oracle.result(entry, root)["matches"])

    def test_pe_tails_reference_requires_the_expected_virtual_sizes(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "frames.json").write_text(json.dumps({"frames": [
                {"screen": "PE_TAILS.HEM v.1.0 (c).SVD.\nset all PE sections for no tails"},
                {"screen": "All Ok\nAll PE sections corrected for no tails"},
            ]}))
            expected = bytearray(oracle.PE)
            for section in range(4):
                at = 0x180 + 40 * section
                expected[at:at + 4] = oracle.PE[at + 8:at + 12]
            changes = [{"offset": f"{at:X}", "before": f"{oracle.PE[at]:02X}",
                        "after": f"{expected[at]:02X}"}
                       for at in range(len(expected)) if oracle.PE[at] != expected[at]]
            entry = {
                "name": "pe-tails", "status": "ok", "input": "pe.exe",
                "input_before": oracle.sha256(oracle.PE),
                "input_after": oracle.sha256(expected),
                "changed": changes, "frames": "frames.json",
            }
            self.assertTrue(oracle.result(entry, root)["matches"])
            self.assertFalse(oracle.result({**entry, "changed": changes[:-1]}, root)["matches"])
            (root / "frames.json").write_text(json.dumps({"frames": []}))
            self.assertFalse(oracle.result(entry, root)["matches"])

    def test_pe_hints_reference_requires_native_export_indices_and_dialogs(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "frames.json").write_text(json.dumps({"frames": [
                {"screen": "PE_HINTS.HEM v.1.0 (c).SVD.\nCorrect all import hints"},
                {"screen": "All Ok\nImport hints corrected"},
            ]}))
            expected = bytearray(oracle.PE)
            expected[0x860:0x862] = (354).to_bytes(2, "little")
            expected[0x86E:0x870] = (633).to_bytes(2, "little")
            changes = [{"offset": f"{at:X}", "before": f"{oracle.PE[at]:02X}",
                        "after": f"{expected[at]:02X}"}
                       for at in range(len(expected)) if oracle.PE[at] != expected[at]]
            entry = {
                "name": "pe-hints", "status": "ok", "input": "pe.exe",
                "input_before": oracle.sha256(oracle.PE),
                "input_after": oracle.sha256(expected),
                "changed": changes, "frames": "frames.json",
            }
            self.assertTrue(oracle.result(entry, root)["matches"])
            self.assertFalse(oracle.result({**entry, "changed": changes[:-1]}, root)["matches"])
            (root / "frames.json").write_text(json.dumps({"frames": []}))
            self.assertFalse(oracle.result(entry, root)["matches"])

    def test_pe_aslr_reference_requires_the_coff_flag_and_dialogs(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            (root / "frames.json").write_text(json.dumps({"frames": [
                {"screen": 'PE_ASLR.HEM v.1.0 (c).SVD.\nset "Relocations Stripped" flag'},
                {"screen": 'All Ok\n"Relocations Stripped" flag is set'},
            ]}))
            expected = bytearray(oracle.PE)
            expected[0x96] = 0x03
            changed = [{"offset": "96", "before": "02", "after": "03"}]
            entry = {
                "name": "pe-aslr", "status": "ok", "input": "pe.exe",
                "input_before": oracle.sha256(oracle.PE),
                "input_after": oracle.sha256(expected),
                "changed": changed, "frames": "frames.json",
            }
            self.assertTrue(oracle.result(entry, root)["matches"])
            self.assertFalse(oracle.result({**entry, "changed": []}, root)["matches"])
            (root / "frames.json").write_text(json.dumps({"frames": []}))
            self.assertFalse(oracle.result(entry, root)["matches"])


if __name__ == "__main__":
    unittest.main()
