"""Independent PE headers and archive failures for the static HEM inventory."""

import hashlib
from io import BytesIO
import struct
import unittest
import warnings
from zipfile import ZipFile

import inventory_hem as inventory


def pe_fixture():
    data = bytearray(1024)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x80)
    struct.pack_into("<4sHHIIIHH", data, 0x80, b"PE\0\0", 0x14C, 1, 0, 0, 0, 224, 0x2102)
    optional = 0x98
    struct.pack_into("<H", data, optional, 0x10B)
    struct.pack_into("<IIIII", data, optional + 16, 0x1180, 0x1000, 0x1000, 0x10000000, 0x1000)
    struct.pack_into("<I", data, optional + 36, 0x200)
    struct.pack_into("<II", data, optional + 56, 0x2000, 0x200)
    struct.pack_into("<H", data, optional + 68, 3)
    struct.pack_into("<I", data, optional + 92, 16)
    for index, rva, size in ((1, 0x1000, 40), (13, 0x1080, 64), (14, 0x1100, 72)):
        struct.pack_into("<II", data, optional + 96 + index * 8, rva, size)
    struct.pack_into("<8sIIIIIIHHI", data, optional + 224, b".test", 0x200, 0x1000, 0x200, 0x200, 0, 0, 0, 0, 0x60000020)

    # Ordinary import by ordinal, with a matching IAT and lookup table.
    struct.pack_into("<IIIII", data, 0x200, 0x1040, 0, 0, 0x1030, 0x1048)
    data[0x230:0x23B] = b"normal.dll\0"
    struct.pack_into("<IIII", data, 0x240, 0x80000007, 0, 0x80000007, 0)

    # Delay import by name. Attributes 1 means the descriptor stores RVAs.
    struct.pack_into("<8I", data, 0x280, 1, 0x10C0, 0, 0x10D0, 0x10D8, 0, 0, 0)
    data[0x2C0:0x2CA] = b"delay.dll\0"
    struct.pack_into("<IIII", data, 0x2D0, 0x10E0, 0, 0x10E0, 0)
    data[0x2E0:0x2EA] = b"\x05\0Delayed\0"
    return bytes(data)


class InventoryTests(unittest.TestCase):
    def test_worker_reports_ordinary_ordinal_delayed_name_and_clr_marker(self):
        result = inventory.inspect_worker(pe_fixture())
        self.assertTrue(result["is_dll"])
        self.assertEqual(result["loader_entry_rva"], 0x1180)
        self.assertEqual(result["imports"], [{"library": "normal.dll", "names": [], "ordinals": [7]}])
        self.assertEqual(result["delay_imports"], [{"library": "delay.dll", "names": ["Delayed"], "ordinals": []}])
        self.assertEqual(result["directories"]["clr"], {"rva": 0x1100, "size": 72, "status": "header-marker"})
        self.assertEqual(result["directories"]["tls"]["status"], "absent")
        self.assertEqual(result["sections"][0]["permissions"], ["read", "execute"])

    def test_worker_reports_invalid_pe(self):
        with self.assertRaisesRegex(ValueError, "invalid PE"):
            inventory.inspect_worker(b"this is not a PE file")

    def test_zip_member_checks_exact_path_and_identity(self):
        buffer = BytesIO()
        data = b"fixture"
        entry = {"path": "plugins/fixture.hem", "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        with ZipFile(buffer, "w") as archive:
            archive.writestr(entry["path"], data)
            archive.writestr("other/fixture.hem", b"different bytes")
        with ZipFile(buffer) as archive:
            self.assertEqual(inventory.checked_member(archive, entry), data)
            with self.assertRaisesRegex(ValueError, "unique exact ZIP path"):
                inventory.checked_member(archive, {**entry, "path": "fixture.hem"})
            with self.assertRaisesRegex(ValueError, "SHA-256 differs"):
                inventory.checked_member(archive, {**entry, "sha256": "0" * 64})

    def test_zip_rejects_duplicate_members_and_excess_bytes(self):
        buffer = BytesIO()
        with warnings.catch_warnings(), ZipFile(buffer, "w") as archive:
            warnings.simplefilter("ignore", UserWarning)
            archive.writestr("fixture.hem", b"first")
            archive.writestr("fixture.hem", b"second")
        with ZipFile(buffer) as archive:
            with self.assertRaisesRegex(ValueError, "unique exact ZIP path"):
                inventory.checked_member(archive, {"path": "fixture.hem"})
        with self.assertRaisesRegex(ValueError, "1 through 4 bytes"):
            inventory.read_bounded(BytesIO(b"12345"), 4)


if __name__ == "__main__":
    unittest.main()
