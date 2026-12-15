from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_hiew_settings_inventory as inventory


class InventoryTests(unittest.TestCase):
    def test_repository_inventory_matches_the_parser_registry(self) -> None:
        self.assertEqual(inventory.check(), "PASS: 98 HIEW 8.63 setting names classified")

    def test_private_audit_reads_names_without_values(self) -> None:
        document = json.loads(inventory.INVENTORY.read_text(encoding="utf-8"))
        names = [
            name
            for group in document["dispositions"].values()
            for name in group["keys"]
        ]
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "private.ini"
            path.write_text(
                "[HiewIni 5.03]\n"
                + "\n".join(f"{name}=private-value" for name in reversed(names))
                + "\n",
                encoding="latin-1",
            )
            message = inventory.check(path)
        self.assertIn("matches the supplied private key-name set", message)
        self.assertNotIn("private-value", message)

    def test_nonexact_groups_require_a_recorded_decision(self) -> None:
        document = json.loads(inventory.INVENTORY.read_text(encoding="utf-8"))
        del document["dispositions"]["additive-equivalent"]["decision"]
        with self.assertRaisesRegex(ValueError, "require an explicit decision"):
            inventory.inventory_names(document)

    def test_unsupported_is_not_a_valid_final_disposition(self) -> None:
        document = json.loads(inventory.INVENTORY.read_text(encoding="utf-8"))
        document["dispositions"]["unsupported"] = {
            "meaning": "stale",
            "keys": [],
        }
        with self.assertRaisesRegex(ValueError, "three setting dispositions"):
            inventory.inventory_names(document)

    def test_private_audit_rejects_a_changed_key_set(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "private.ini"
            path.write_text("[HiewIni 5.03]\nFuture=secret\n", encoding="latin-1")
            with self.assertRaisesRegex(ValueError, "key-name set differs"):
                inventory.check(path)


if __name__ == "__main__":
    unittest.main()
