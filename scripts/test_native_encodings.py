"""Independent malformed-input and precision regressions for generated mappings."""

import importlib.util
import struct
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("native_encodings", Path(__file__).with_name("generate_native_encodings.py"))
GENERATOR = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GENERATOR)


def fixture(body, maximum=1, kind="SBCS"):
    return (f'<code_set_name> "independently-authored-test"\n'
            f'<mb_cur_min> 1\n<mb_cur_max> {maximum}\n<uconv_class> "{kind}"\n'
            f'CHARMAP\n{body}\nEND CHARMAP\n').encode()


class StrictUcmTests(unittest.TestCase):
    def parse(self, body, maximum=1, kind="SBCS"):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "fixture.ucm"
            path.write_bytes(fixture(body, maximum, kind))
            return GENERATOR.read_ucm(path, maximum > 1)

    def test_roundtrip_reverse_fallback_and_best_fit_are_distinct(self):
        _, _, _, decode, encode, ignored = self.parse(
            r"<U0041> \x41 |0" "\n"
            r"<U00C1> \x41 |1" "\n"
            r"<U003F> \x3F |2" "\n"
            r"<U0041> \x80 |3" "\n"
            r"<U0100> \x41 |4")
        self.assertEqual(decode, {b"A": 65, b"\x80": 65 | GENERATOR.DECODE_ONLY})
        self.assertEqual(encode, {65: b"A"})
        self.assertEqual(ignored, {"1": 1, "2": 1, "4": 1})
        row = GENERATOR.pack_single(decode, encode)
        self.assertEqual(len(row), GENERATOR.SBCS_STRIDE)
        self.assertEqual(struct.unpack_from("<I", row, 0), (GENERATOR.UNDEFINED,))
        self.assertEqual(struct.unpack_from("<I", row, 0x80 * 4), (65 | GENERATOR.DECODE_ONLY,))
        self.assertEqual(struct.unpack_from("<H", row, 1024), (1,))
        self.assertEqual(row[1026], 65)

    def test_ambiguous_roundtrip_inverse_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "conflicting exact inverse"):
            self.parse(r"<U0041> \x41 |0" "\n" r"<U0041> \x80 |0")

    def test_ambiguous_decode_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "conflicting decode mapping"):
            self.parse(r"<U0041> \x41 |0" "\n" r"<U0042> \x41 |3")

    def test_surrogates_and_out_of_range_scalars_are_rejected(self):
        for scalar in ("D800", "DFFF", "110000"):
            with self.subTest(scalar=scalar), self.assertRaisesRegex(ValueError, "invalid Unicode scalar"):
                self.parse(f"<U{scalar}> \\x41 |0")

    def test_multiscalar_record_is_not_silently_dropped(self):
        with self.assertRaisesRegex(ValueError, "unsupported mapping record"):
            self.parse(r"<U0041><U0301> \x41 |0")

    def test_multibyte_converter_cannot_be_mislabelled_sbcs(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "fixture.ucm"
            path.write_bytes(fixture(r"<U3042> \x82\xA0 |0", 2, "MBCS"))
            with self.assertRaisesRegex(ValueError, "not SBCS"):
                GENERATOR.read_ucm(path)

    def test_prefix_free_multibyte_records_are_required(self):
        with self.assertRaisesRegex(ValueError, "non-prefix-free"):
            self.parse(r"<U0041> \x82 |0" "\n" r"<U3042> \x82\xA0 |0", 2, "MBCS")

    def test_euc_three_byte_mapping_is_exact(self):
        _, _, maximum, decode, encode, _ = self.parse(r"<U02D8> \x8F\xA2\xAF |0", 3, "MBCS")
        self.assertEqual(maximum, 3)
        self.assertEqual(decode, {b"\x8f\xa2\xaf": 0x02D8})
        self.assertEqual(encode, {0x02D8: b"\x8f\xa2\xaf"})
        self.assertEqual(GENERATOR.key(b"\x8f\xa2\xaf"), 0x038FA2AF)

    def test_stateless_prefix_rejects_long_sequences_and_stateful_classes(self):
        for kind, maximum in [("MBCS", 4), ("EBCDIC_STATEFUL", 2)]:
            with self.subTest(kind=kind), self.assertRaisesRegex(ValueError, "not a supported stateless"):
                self.parse(r"<U0041> \x41 |0", maximum, kind)

    def test_normalization_does_not_conflate_different_encodings(self):
        self.assertEqual(GENERATOR.normalize("ISO_8859-1"), GENERATOR.normalize("iso-8859-1"))
        self.assertNotEqual(GENERATOR.normalize("ISO-8859-1"), GENERATOR.normalize("windows-1252"))


if __name__ == "__main__":
    unittest.main()
