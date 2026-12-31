"""Tests of the HEM corpus manifest and of hem_corpus.py without the network."""

from __future__ import annotations

import argparse
import io
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock
from urllib.error import URLError

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_corpus as corpus  # noqa: E402


def tiny_dll(exports=("Hem_Load",), imports=("KERNEL32.dll",), section=".text") -> bytes:
    """A PE32 DLL with one section that holds its export and import tables."""
    data = bytearray(0x400)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x40)
    data[0x40:0x44] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", data, 0x44, 0x14C, 1, 0, 0, 0, 0xE0, 0x2102)
    optional = 0x58
    struct.pack_into("<H", data, optional, 0x10B)
    struct.pack_into("<HH", data, optional + 68, 2, 0x0100)
    struct.pack_into("<I", data, optional + 92, 16)
    base = 0x1000
    text = bytearray(0x200)
    strings = 0x100
    names = []
    for name in exports:
        names.append(base + strings)
        text[strings:strings + len(name) + 1] = name.encode() + b"\0"
        strings += len(name) + 1
    struct.pack_into("<IIHHIIIIII", text, 0, 0, 0, 0, 0, base + strings, 1, len(exports), len(exports),
                     base + 0x80, base + 0x40)
    for index, address in enumerate(names):
        struct.pack_into("<I", text, 0x40 + 4 * index, address)
    imports_at = 0x180
    for index, name in enumerate(imports):
        text[strings:strings + len(name) + 1] = name.encode() + b"\0"
        struct.pack_into("<I", text, imports_at + 20 * index + 12, base + strings)
        strings += len(name) + 1
    struct.pack_into("<II", data, optional + 96, base, 0x28)
    struct.pack_into("<II", data, optional + 104, base + imports_at, 20 * (len(imports) + 1))
    header = optional + 0xE0
    data[header:header + 8] = section.encode().ljust(8, b"\0")
    struct.pack_into("<IIII", data, header + 8, 0x200, base, 0x200, 0x200)
    data[0x200:0x400] = text
    return bytes(data)


def zip_of(files: dict[str, bytes]) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name, data in files.items():
            archive.writestr(name, data)
    return buffer.getvalue()


class ManifestTests(unittest.TestCase):
    def test_the_manifest_pins_the_variants(self):
        manifest = corpus.load_manifest()
        variants = manifest["variants"]
        self.assertEqual(len(variants), 35)
        collections = [variant["collection"] for variant in variants]
        self.assertEqual((collections.count("dosprog"), collections.count("svd-rebuild"),
                          collections.count("author-release"), collections.count("official-sdk"),
                          collections.count("official-catalog")), (20, 3, 4, 1, 7))
        for variant in variants:
            with self.subTest(variant=variant["id"]):
                self.assertRegex(variant["archive"]["sha256"], r"^[0-9a-f]{64}$")
                self.assertTrue(variant["declared_version"] and variant["declared_version_source"])
                self.assertIn(variant["support"], ("included", "excluded"))
                self.assertEqual(variant["support"] == "excluded", "support_reason" in variant)
                modules = [module for module in variant["modules"] if module["kind"] == "module"]
                self.assertTrue(modules)
                pinned = {entry["path"] for entry in variant["files"]}
                for module in modules:
                    self.assertIn(module["path"], pinned)
                    self.assertEqual(module["machine"], "x86")
                    self.assertIn("Hem_Load", module["exports"])
                self.assertTrue(variant["license"])

    def test_variants_of_one_plugin_stay_apart(self):
        variants = corpus.load_manifest()["variants"]
        for plugin in ("copyas", "hashes", "keyhelp"):
            found = [variant for variant in variants if variant["plugin"] == plugin]
            self.assertEqual(len(found), 2)
            self.assertNotEqual(found[0]["archive"]["sha256"], found[1]["archive"]["sha256"])

    def test_only_sector_is_excluded(self):
        excluded = [variant["id"] for variant in corpus.load_manifest()["variants"]
                    if variant["support"] == "excluded"]
        self.assertEqual(excluded, ["dosprog-sector"])


class FormatTests(unittest.TestCase):
    def test_an_html_page_is_not_an_archive(self):
        with self.assertRaisesRegex(corpus.CorpusError, "HTML page"):
            corpus.archive_format(b"\r\n<!DOCTYPE html><html><body>Not found</body></html>")

    def test_unknown_bytes_are_not_an_archive(self):
        with self.assertRaisesRegex(corpus.CorpusError, "not a ZIP or RAR"):
            corpus.archive_format(b"\x7fELF\x01\x01")

    def test_zip_and_rar_are_recognized(self):
        self.assertEqual(corpus.archive_format(zip_of({"a": b""})), "zip")
        self.assertEqual(corpus.archive_format(b"Rar!\x1a\x07\x00" + bytes(16)), "rar")

    def test_a_served_name_becomes_a_plain_base_name(self):
        headers = {"Content-Disposition": 'attachment; filename="..\\\\x/HEM_goto.ver.0.001a.rar"'}
        self.assertEqual(corpus.served_name(headers, "http://host/dl.php?id=1"), "HEM_goto.ver.0.001a.rar")

    def test_the_module_headers_are_read(self):
        details = corpus.inspect_module(tiny_dll(exports=("Hem_Load", "Hem_Unload"),
                                                 imports=("KERNEL32.dll", "USER32.dll")))
        self.assertEqual(details["machine"], "x86")
        self.assertTrue(details["dll"] and details["hem_entry"] and details["dep_compatible"])
        self.assertEqual(details["exports"], ["Hem_Load", "Hem_Unload"])
        self.assertEqual(details["imports"], ["KERNEL32.dll", "USER32.dll"])
        self.assertIsNone(details["packer"])
        self.assertEqual(corpus.inspect_module(tiny_dll(section="UPX0"))["packer"], "UPX")

    def test_a_truncated_module_is_an_error(self):
        with self.assertRaisesRegex(corpus.CorpusError, "truncated"):
            corpus.inspect_module(tiny_dll()[:0x60])

    def test_an_unsafe_zip_path_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(corpus.CorpusError, "unsafe path"):
                corpus.unpack_zip(zip_of({"../evil.hem": b"x"}), Path(folder))


class CacheTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.cache = Path(self.folder.name) / "cache"
        self.manifest_path = Path(self.folder.name) / "corpus.json"
        self.archive = zip_of({"plugin/TEST.HEM": tiny_dll(), "plugin/README.txt": b"MIT License\n"})
        self.variant = {"id": "test-plugin", "plugin": "plugin", "support": "included",
                        "url": "https://example.invalid/plugin.zip"}
        self.manifest = {"variants": [self.variant]}
        patches = [mock.patch.object(corpus, "MANIFEST", self.manifest_path),
                   mock.patch.object(corpus, "ROOT", Path(self.folder.name)),
                   mock.patch.object(corpus, "EVIDENCE", [])]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)

    def tearDown(self):
        self.folder.cleanup()

    def arguments(self, **values) -> argparse.Namespace:
        return argparse.Namespace(**{"cache": self.cache, "variant": None, "refresh": False, "arcforge": None,
                                     **values})

    def fetch_serving(self, data: bytes) -> list[str]:
        with mock.patch.object(corpus, "download", return_value=(data, "plugin.zip")):
            return corpus.fetch(self.arguments(), self.manifest)

    def test_a_new_variant_is_pinned_only_by_pin(self):
        errors = self.fetch_serving(self.archive)
        self.assertIn("not pinned yet", errors[0])
        self.assertEqual(corpus.pin(self.arguments(), self.manifest), [])
        self.assertEqual(self.variant["archive"]["sha256"], corpus.sha256(self.archive))
        self.assertEqual([entry["kind"] for entry in self.variant["files"]], ["document", "module"])
        self.assertEqual(self.variant["license"], "plugin/README.txt mentions MIT License")
        self.assertEqual(json.loads(self.manifest_path.read_text())["variants"][0]["files"],
                         self.variant["files"])
        self.assertEqual(corpus.prepare(self.arguments(), self.manifest), [])
        prepared = json.loads((self.cache / "prepared.json").read_text())
        self.assertEqual(prepared["variants"][0]["modules"], ["plugin/TEST.HEM"])
        self.assertEqual((self.cache / "variants/test-plugin/plugin/TEST.HEM").read_bytes(), tiny_dll())

    def test_changed_bytes_at_the_same_url_are_kept_apart_until_pinned(self):
        self.fetch_serving(self.archive)
        corpus.pin(self.arguments(), self.manifest)
        pinned = corpus.archive_path(self.cache, self.variant)
        changed = zip_of({"plugin/TEST.HEM": tiny_dll(exports=("Hem_Load", "Hem_Unload"))})
        with mock.patch.object(corpus, "download", return_value=(changed, "plugin.zip")):
            errors = corpus.fetch(self.arguments(refresh=True), self.manifest)
        self.assertIn("not the pinned", errors[0])
        self.assertEqual(pinned.read_bytes(), self.archive)
        self.assertEqual(pinned.with_name("plugin.zip.new").read_bytes(), changed)
        self.assertEqual(corpus.prepare(self.arguments(), self.manifest), [])
        self.assertEqual(corpus.pin(self.arguments(), self.manifest), [])
        self.assertEqual(self.variant["archive"]["sha256"], corpus.sha256(changed))
        self.assertEqual(sorted(path.name for path in pinned.parent.iterdir()), ["plugin.zip"])

    def test_qualification_retries_a_timeout_once_and_checks_the_result(self):
        self.variant["archive"] = {"name": "plugin.zip", "sha256": corpus.sha256(self.archive)}
        timeout = URLError(TimeoutError("connection timed out"))
        with mock.patch.object(corpus, "download", side_effect=[timeout, (self.archive, "plugin.zip")]) as get, \
                mock.patch("time.sleep"):
            self.assertEqual(corpus.fetch(self.arguments(fail_fast=True), self.manifest), [])
        self.assertEqual(get.call_args_list, [mock.call(self.variant["url"])] * 2)
        cached = corpus.archive_path(self.cache, self.variant)
        self.assertEqual(cached.read_bytes(), self.archive)

        changed = zip_of({"plugin/TEST.HEM": tiny_dll()})
        read_timeout = TimeoutError("read timed out")
        with mock.patch.object(corpus, "download", side_effect=[read_timeout, (changed, "plugin.zip")]), \
                mock.patch("time.sleep"):
            errors = corpus.fetch(self.arguments(fail_fast=True, refresh=True), self.manifest)
        self.assertIn("not the pinned", errors[0])
        self.assertEqual(cached.read_bytes(), self.archive)

    def test_qualification_stops_on_a_repeated_timeout_instead_of_waiting_for_every_archive(self):
        manifest = {"variants": [dict(self.variant, id=f"sample-{n}") for n in range(22)]}
        timeout = URLError(TimeoutError("connection timed out"))
        with mock.patch.object(corpus, "download", side_effect=timeout) as get, mock.patch("time.sleep") as delay:
            errors = corpus.fetch(self.arguments(fail_fast=True), manifest)
        delay.assert_called_once_with(2)
        self.assertEqual(get.call_count, 2)
        self.assertEqual(len(errors), 1)
        self.assertIn("sample-0", errors[0])
        self.assertIn("example.invalid", errors[0])
        self.assertFalse(self.cache.exists())

        with mock.patch.object(corpus, "download", side_effect=timeout) as get:
            self.assertEqual(len(corpus.fetch(self.arguments(), manifest)), 22)
        self.assertEqual(get.call_count, 22)

    def test_qualification_does_not_retry_other_errors(self):
        for failure in (URLError("unavailable"), corpus.CorpusError("invalid archive")):
            with self.subTest(failure=failure), mock.patch.object(corpus, "download", side_effect=failure) as get:
                errors = corpus.fetch(self.arguments(fail_fast=True), self.manifest)
                self.assertEqual(len(errors), 1)
                get.assert_called_once_with(self.variant["url"])

    def test_a_failed_source_falls_back_to_a_mirror_that_matches_the_pin(self):
        self.fetch_serving(self.archive)
        corpus.pin(self.arguments(), self.manifest)
        mirror = Path(self.folder.name) / "mirror"
        self.assertEqual(corpus.mirror(self.arguments(output=mirror), self.manifest), [])
        sources = json.loads((mirror / "sources.json").read_text())
        self.assertEqual(sources["variants"][0]["archive"]["sha256"], corpus.sha256(self.archive))
        cached = corpus.archive_path(self.cache, self.variant)
        cached.unlink()
        with mock.patch.object(corpus, "download", side_effect=OSError("gone")):
            self.assertEqual(corpus.fetch(self.arguments(mirror=mirror), self.manifest), [])
        self.assertEqual(cached.read_bytes(), self.archive)
        cached.unlink()
        with mock.patch.object(corpus, "download", side_effect=AssertionError("network")):
            self.assertEqual(corpus.fetch(self.arguments(mirror=mirror, offline=True), self.manifest), [])
        self.assertEqual(cached.read_bytes(), self.archive)

    def test_qualification_takes_the_rest_of_an_unreachable_host_from_the_mirror(self):
        pinned = {"name": "plugin.zip", "sha256": corpus.sha256(self.archive)}
        down = [dict(self.variant, id=f"down-{n}", archive=pinned) for n in range(3)]
        up = dict(self.variant, id="up", url="https://reachable.invalid/plugin.zip", archive=pinned)
        manifest = {"variants": [down[0], up, down[1], down[2]]}
        mirror = Path(self.folder.name) / "mirror"
        for variant in down:
            copy = mirror / "archives" / variant["id"] / "plugin.zip"
            copy.parent.mkdir(parents=True)
            copy.write_bytes(self.archive)

        def serve(url):
            if url == up["url"]:
                return self.archive, "plugin.zip"
            raise URLError(TimeoutError("connection timed out"))

        arguments = self.arguments(fail_fast=True, mirror=mirror)
        with mock.patch.object(corpus, "download", side_effect=serve) as get, mock.patch("time.sleep"):
            self.assertEqual(corpus.fetch(arguments, manifest), [])
        self.assertEqual([call.args[0] for call in get.call_args_list],
                         [self.variant["url"], self.variant["url"], up["url"]])
        for variant in manifest["variants"]:
            self.assertEqual(corpus.archive_path(self.cache, variant).read_bytes(), self.archive)

        for variant in down:
            corpus.archive_path(self.cache, variant).unlink()
        (mirror / "archives/down-1/plugin.zip").unlink()
        with mock.patch.object(corpus, "download", side_effect=serve) as get, mock.patch("time.sleep"):
            errors = corpus.fetch(arguments, manifest)
        self.assertEqual(get.call_count, 2)
        self.assertEqual(len(errors), 1)
        self.assertIn("down-1: example.invalid", errors[0])
        self.assertFalse(corpus.archive_path(self.cache, down[2]).exists())

    def test_a_mirror_cannot_change_a_byte_or_hide_a_changed_source(self):
        self.fetch_serving(self.archive)
        corpus.pin(self.arguments(), self.manifest)
        mirror = Path(self.folder.name) / "mirror"
        corpus.mirror(self.arguments(output=mirror), self.manifest)
        cached = corpus.archive_path(self.cache, self.variant)
        cached.unlink()
        changed = zip_of({"plugin/TEST.HEM": tiny_dll(exports=("Hem_Load", "Hem_Unload"))})
        with mock.patch.object(corpus, "download", return_value=(changed, "plugin.zip")):
            errors = corpus.fetch(self.arguments(mirror=mirror), self.manifest)
        self.assertIn("not the pinned", errors[0])
        self.assertEqual(cached.read_bytes(), self.archive)
        cached.unlink()
        mirrored = mirror / "archives/test-plugin/plugin.zip"
        mirrored.write_bytes(changed)
        with mock.patch.object(corpus, "download", side_effect=OSError("gone")):
            errors = corpus.fetch(self.arguments(mirror=mirror), self.manifest)
        self.assertIn("does not match its pin", errors[0])
        self.assertFalse(cached.exists())

    def test_a_missing_or_altered_archive_is_a_preparation_error(self):
        self.fetch_serving(self.archive)
        corpus.pin(self.arguments(), self.manifest)
        pinned = corpus.archive_path(self.cache, self.variant)
        altered = bytearray(self.archive)
        altered[10] ^= 1
        pinned.write_bytes(bytes(altered))
        self.assertIn("does not match its pinned SHA-256", corpus.prepare(self.arguments(), self.manifest)[0])
        pinned.unlink()
        self.assertIn("run fetch", corpus.prepare(self.arguments(), self.manifest)[0])
        self.assertEqual(json.loads((self.cache / "prepared.json").read_text())["variants"], [])

    def test_an_archive_without_a_module_is_not_pinned(self):
        self.fetch_serving(zip_of({"README.txt": b"nothing"}))
        self.assertIn("no file exports Hem_Load", corpus.pin(self.arguments(), self.manifest)[0])
        self.assertNotIn("archive", self.variant)

    def test_a_rar_archive_needs_arcforge(self):
        with mock.patch.dict(corpus.os.environ, {"HIEWBIE_ARCFORGE": ""}), \
                mock.patch.object(corpus.shutil, "which", return_value=None):
            with self.assertRaisesRegex(corpus.CorpusError, "arcforge-cli"):
                corpus.arcforge(self.arguments())


if __name__ == "__main__":
    unittest.main()
