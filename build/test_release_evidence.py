"""The runtime class of a QEMU qualification follows its recorded accelerator."""

import json
from pathlib import Path
import tempfile
import unittest

import release_evidence


class AcceleratorTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.out = Path(temporary.name)
        identity = {"target": "x86_64-unknown-linux-gnu", "sha256": "ab" * 32}
        (self.out / "inspected.json").write_text(json.dumps({
            "identity": identity, "inspection": {"baseline_id": "baseline"},
        }))
        (self.out / "qemu.txt").write_text("QEMU emulator version 8.2.2\n")
        result = {"sha256": identity["sha256"], "machine": "x86_64", "versions": {"os": "22.04"},
                  "features": [], "checks": ["startup"], "verified_capabilities": []}
        (self.out / "runtime.log").write_text(f"HIEWBIE_RUNTIME_JSON={json.dumps(result)}\n")

    def environment(self):
        evidence = release_evidence.runtime_evidence(self.out, "linux", "Ubuntu Base 22.04.5")
        return evidence["runtime"]["environment"]

    def test_tcg_is_emulation_and_the_default(self):
        environment = self.environment()
        self.assertEqual(environment["class"], "emulated")
        self.assertEqual(environment["description"],
                         "QEMU emulator version 8.2.2, full-system TCG, Ubuntu Base 22.04.5")
        (self.out / "accel.txt").write_text("tcg\n")
        self.assertEqual(self.environment()["class"], "emulated")

    def test_kvm_is_a_virtual_machine(self):
        (self.out / "accel.txt").write_text("kvm\n")
        environment = self.environment()
        self.assertEqual(environment["class"], "virtual-machine")
        self.assertEqual(environment["description"],
                         "QEMU emulator version 8.2.2, KVM on the host CPU, Ubuntu Base 22.04.5")

    def test_an_unknown_accelerator_is_refused(self):
        (self.out / "accel.txt").write_text("hvf\n")
        with self.assertRaisesRegex(SystemExit, "unknown QEMU accelerator"):
            self.environment()


if __name__ == "__main__":
    unittest.main()
