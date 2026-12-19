"""Tests for the hardware replay record of a qualified GNU/Linux archive."""

import io
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hardware_replay


def detector(container, vm):
    """systemd-detect-virt answers as (exit status, output) per option."""
    def detect(command, **_):
        status, output = container if command[-1] == "--container" else vm
        return subprocess.CompletedProcess(command, status, f"{output}\n", "")
    return detect


class RuntimeClassTests(unittest.TestCase):
    def test_a_hosted_runner_is_a_virtual_machine_and_bare_metal_is_native(self):
        self.assertEqual(hardware_replay.runtime_class(detector((1, "none"), (0, "microsoft"))),
                         ("virtual-machine", "microsoft hypervisor"))
        self.assertEqual(hardware_replay.runtime_class(detector((1, "none"), (1, "none"))),
                         ("native", "bare metal"))

    def test_a_container_or_an_emulating_qemu_guest_is_refused(self):
        with self.assertRaisesRegex(SystemExit, "inside a container"):
            hardware_replay.runtime_class(detector((0, "docker"), (0, "microsoft")))
        with self.assertRaisesRegex(SystemExit, "emulation"):
            hardware_replay.runtime_class(detector((1, "none"), (0, "qemu")))

    def test_a_failed_detection_is_not_bare_metal(self):
        with self.assertRaisesRegex(SystemExit, "failed"):
            hardware_replay.runtime_class(detector((1, "none"), (2, "")))


class ResultTests(unittest.TestCase):
    def test_exactly_one_runtime_result_is_read(self):
        log = 'passed\nHIEWBIE_RUNTIME_JSON={"sha256": "ab"}\nKernel release: 6.8.0\n'
        self.assertEqual(hardware_replay.result_of(log), {"sha256": "ab"})
        for log in ("passed\n", 'HIEWBIE_RUNTIME_JSON={}\nHIEWBIE_RUNTIME_JSON={}\n'):
            with self.subTest(log=log), self.assertRaisesRegex(SystemExit, "exactly one"):
                hardware_replay.result_of(log)


class ExtractTests(unittest.TestCase):
    def archive(self, directory, link=False):
        path = Path(directory) / "hiewbie-0.1.0-aarch64-unknown-linux-gnu.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            for name in hardware_replay.EXECUTABLES:
                member = tarfile.TarInfo(f"hiewbie-0.1.0-aarch64-unknown-linux-gnu/{name}")
                if link and name == "hiewbie":
                    member.type = tarfile.SYMTYPE
                    member.linkname = "/bin/sh"
                    tar.addfile(member)
                    continue
                data = f"{name} bytes".encode()
                member.size = len(data)
                tar.addfile(member, io.BytesIO(data))
        return path

    def test_both_executables_are_extracted_and_made_executable(self):
        with tempfile.TemporaryDirectory() as directory:
            probe = Path(directory) / "probe"
            probe.mkdir()
            hardware_replay.extract(self.archive(directory), "hiewbie-0.1.0-aarch64-unknown-linux-gnu", probe)
            for name in hardware_replay.EXECUTABLES:
                self.assertEqual((probe / name).read_bytes(), f"{name} bytes".encode())
                self.assertEqual((probe / name).stat().st_mode & 0o777, 0o755)

    def test_a_link_in_place_of_the_editor_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            probe = Path(directory) / "probe"
            probe.mkdir()
            with self.assertRaisesRegex(SystemExit, "other than a file"):
                hardware_replay.extract(self.archive(directory, link=True),
                                        "hiewbie-0.1.0-aarch64-unknown-linux-gnu", probe)


if __name__ == "__main__":
    unittest.main()
