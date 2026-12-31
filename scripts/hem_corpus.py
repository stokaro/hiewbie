#!/usr/bin/env python3
"""The corpus of original HEM modules that compatibility checks run (#585).

The manifest, docs/evidence/hem/corpus.json, names each variant: where its
archive comes from, who made it, and the version its source declares. `pin`
adds what was measured: the archive and file hashes and what the modules'
PE headers say. The archives and the files in them stay in an ignored cache.

    hem_corpus.py fetch   [--cache DIR] [--refresh] [--fail-fast] [--mirror DIR [--offline]] [--variant ID ...]
    hem_corpus.py prepare [--cache DIR] [--arcforge PATH] [--variant ID ...]
    hem_corpus.py pin     [--cache DIR] [--arcforge PATH] [--variant ID ...]
    hem_corpus.py mirror  [--cache DIR] --output DIR [--variant ID ...]

`fetch` is the only command that uses the network. It downloads each archive
that the cache lacks; with `--refresh` it downloads them all again and compares
them with the pinned hashes. An archive whose bytes differ from its pin is kept
as `NAME.new` beside the pinned copy and the command fails. `prepare` checks
each cached archive against its pin, unpacks it into `variants/ID`, checks every
file, and writes `prepared.json` for the runners; anything missing or different
is a preparation error. `pin` is the explicit step that accepts new bytes: it
takes `NAME.new` in place of the cached archive and rewrites the measured parts
of the manifest. ZIP archives are read with Python; RAR archives, among them the
RAR 2.0 archives of the dosprog collection, need `arcforge-cli` from
https://github.com/stokaro/arcforge (`--arcforge`, `HIEWBIE_ARCFORGE` or PATH).

A mirror keeps the pinned archives in case a source disappears: `mirror`
writes them from the cache as `archives/ID/NAME` with `sources.json`, and
`fetch --mirror DIR` takes an archive from there when its source fails, or
with `--offline` without the network. The pins decide in both cases, so the
mirror cannot change a byte. Most archives carry no license that allows
redistribution, so the project keeps its mirror private.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "docs/evidence/hem/corpus.json"
# Records whose reports name what a module says about itself, by its SHA-256.
EVIDENCE = [ROOT / "docs/evidence/hem/windows-helper-reference.json",
            ROOT / "docs/evidence/hem/windows-helper-runtimes.json"]
CACHE = ROOT / "target/hem-corpus"
USER_AGENT = "hiewbie-hem-corpus/1"

# Bounds for untrusted input.
ARCHIVE_LIMIT = 32 << 20
FILE_LIMIT = 16 << 20
FILES_LIMIT = 256
NAMES_LIMIT = 512

ZIP_MAGIC = (b"PK\x03\x04", b"PK\x05\x06")
RAR_MAGIC = (b"Rar!\x1a\x07\x00", b"Rar!\x1a\x07\x01\x00")
DOCUMENT_SUFFIXES = {".txt", ".nfo", ".diz", ".md", ".htm", ".html", ".rtf", ".doc", ".pdf"}
LICENSE_NAME = re.compile(r"^(licen[cs]e|copying|unlicense)", re.IGNORECASE)
LICENSE_TEXT = re.compile(rb"(MIT License|GNU (Lesser |Library )?General Public License|Apache License|"
                          rb"BSD [0-9]-Clause|Mozilla Public License|public domain|freeware)", re.IGNORECASE)
# Measured fields that `pin` writes; every other field of a variant is written by hand.
MEASURED = ("archive", "files", "modules", "documents", "license")


class CorpusError(Exception):
    """A problem with one variant, reported with its id."""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def archive_format(data: bytes) -> str:
    """Names the archive format, or explains what was served instead."""
    if data.startswith(ZIP_MAGIC):
        return "zip"
    if data.startswith(RAR_MAGIC):
        return "rar"
    head = data[:512].lstrip().lower()
    if head.startswith((b"<!doctype", b"<html", b"<?xml", b"<head", b"<body")) or b"<html" in head:
        raise CorpusError("the server sent an HTML page, not an archive")
    raise CorpusError(f"not a ZIP or RAR archive (starts with {data[:8].hex()})")


def safe_name(name: str) -> str:
    """A file name from a server, reduced to a plain base name."""
    name = name.replace("\\", "/").rsplit("/", 1)[-1].strip().strip(".")
    name = re.sub(r"[^A-Za-z0-9._()!+ -]", "_", name)
    if not name:
        raise CorpusError("the server named no usable file")
    return name[:128]


def served_name(headers, url: str) -> str:
    disposition = headers.get("Content-Disposition") or ""
    match = re.search(r'filename\*?=(?:UTF-8\'\')?"?([^";]+)"?', disposition)
    return safe_name(match.group(1) if match else url.rsplit("/", 1)[-1].split("?", 1)[0])


def download(url: str) -> tuple[bytes, str]:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=120) as response:
        data = response.read(ARCHIVE_LIMIT + 1)
        if len(data) > ARCHIVE_LIMIT:
            raise CorpusError(f"the archive is larger than {ARCHIVE_LIMIT} bytes")
        name = served_name(response.headers, url)
    archive_format(data)
    return data, name


# ---------------------------------------------------------------- PE headers


class Pe:
    """A bounded reader of the PE headers of an untrusted file."""

    def __init__(self, data: bytes):
        self.data = data
        if data[:2] != b"MZ":
            raise CorpusError("no MZ header")
        self.header = self.u32(0x3C)
        if self.bytes(self.header, 4) != b"PE\0\0":
            raise CorpusError("no PE header")
        self.machine, count, self.timestamp = struct.unpack_from("<HHI", self.bytes(self.header + 4, 8))
        optional_size, self.characteristics = struct.unpack_from("<HH", self.bytes(self.header + 20, 4))
        self.optional = self.header + 24
        magic = self.u16(self.optional)
        if magic not in (0x10B, 0x20B):
            raise CorpusError(f"unknown optional header magic {magic:#x}")
        self.plus = magic == 0x20B
        self.subsystem = self.u16(self.optional + 68)
        self.dll_characteristics = self.u16(self.optional + 70)
        directories = self.optional + (112 if self.plus else 96)
        count_directories = min(self.u32(directories - 4), 16)
        self.directories = [struct.unpack_from("<II", self.bytes(directories + 8 * index, 8))
                            for index in range(count_directories)]
        sections = self.optional + optional_size
        if count > 96:
            raise CorpusError(f"{count} sections")
        self.sections = []
        for index in range(count):
            entry = self.bytes(sections + 40 * index, 40)
            name = entry[:8].rstrip(b"\0").decode("latin-1")
            virtual_size, address, raw_size, raw_offset = struct.unpack_from("<IIII", entry, 8)
            self.sections.append((name, address, max(virtual_size, raw_size), raw_offset, raw_size))

    def bytes(self, offset: int, length: int) -> bytes:
        if offset < 0 or length < 0 or offset + length > len(self.data):
            raise CorpusError(f"truncated at {offset:#x}")
        return self.data[offset:offset + length]

    def u16(self, offset: int) -> int:
        return struct.unpack_from("<H", self.bytes(offset, 2))[0]

    def u32(self, offset: int) -> int:
        return struct.unpack_from("<I", self.bytes(offset, 4))[0]

    def offset(self, rva: int) -> int | None:
        for _, address, size, raw_offset, raw_size in self.sections:
            if address <= rva < address + size and rva - address < raw_size:
                return raw_offset + rva - address
        return None

    def string(self, rva: int, limit: int = 256) -> str:
        offset = self.offset(rva)
        if offset is None:
            raise CorpusError(f"name at RVA {rva:#x} is outside the file")
        end = self.data.find(b"\0", offset, offset + limit)
        if end < 0:
            raise CorpusError(f"name at RVA {rva:#x} is not terminated")
        return self.data[offset:end].decode("latin-1")

    def exports(self) -> list[str]:
        if not self.directories or not self.directories[0][0]:
            return []
        offset = self.offset(self.directories[0][0])
        if offset is None:
            return []
        count, _, names = struct.unpack_from("<III", self.bytes(offset + 24, 12))
        if count > NAMES_LIMIT:
            raise CorpusError(f"{count} exported names")
        table = self.offset(names)
        if table is None:
            return []
        return [self.string(self.u32(table + 4 * index)) for index in range(count)]

    def imports(self) -> list[str]:
        if len(self.directories) < 2 or not self.directories[1][0]:
            return []
        offset = self.offset(self.directories[1][0])
        found = []
        while offset is not None and len(found) < NAMES_LIMIT:
            entry = self.bytes(offset, 20)
            if entry == bytes(20):
                break
            found.append(self.string(struct.unpack_from("<I", entry, 12)[0]))
            offset += 20
        return found

    def file_version(self) -> str | None:
        """The FileVersion of the fixed version information, if any."""
        if len(self.directories) < 3 or not self.directories[2][0]:
            return None
        start = self.offset(self.directories[2][0])
        if start is None:
            return None
        resources = self.data[start:start + self.directories[2][1]]
        index = resources.find(b"\xbd\x04\xef\xfe")
        if index < 0 or index + 20 > len(resources):
            return None
        high, low = struct.unpack_from("<II", resources, index + 8)
        return f"{high >> 16}.{high & 0xFFFF}.{low >> 16}.{low & 0xFFFF}"

    def packer(self) -> str | None:
        names = {name.lower() for name, *_ in self.sections}
        if names & {"upx0", "upx1"}:
            return "UPX"
        if ".aspack" in names or ".adata" in names:
            return "ASPack"
        if names & {"pec1", "pec2", ".pec"} or any(name.startswith("pec") for name in names):
            return "PECompact"
        return None


MACHINES = {0x14C: "x86", 0x8664: "x86-64", 0xAA64: "AArch64", 0x1C4: "ARMv7"}


def inspect_module(data: bytes) -> dict:
    pe = Pe(data)
    exports = pe.exports()
    return {
        "machine": MACHINES.get(pe.machine, f"{pe.machine:#06x}"),
        "dll": bool(pe.characteristics & 0x2000),
        "hem_entry": "Hem_Load" in exports,
        "exports": exports,
        "imports": pe.imports(),
        "sections": [name for name, *_ in pe.sections],
        "packer": pe.packer(),
        "dep_compatible": bool(pe.dll_characteristics & 0x0100),
        "file_version": pe.file_version(),
    }


# ---------------------------------------------------------------- archives


def unpack_zip(data: bytes, target: Path) -> None:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        members = [info for info in archive.infolist() if not info.is_dir()]
        if len(members) > FILES_LIMIT:
            raise CorpusError(f"{len(members)} files in the archive")
        for info in members:
            path = member_path(info.filename)
            if info.file_size > FILE_LIMIT:
                raise CorpusError(f"{info.filename} is larger than {FILE_LIMIT} bytes")
            destination = target / path
            if destination.exists():
                raise CorpusError(f"{info.filename} appears twice")
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(archive.read(info))


def member_path(name: str) -> PurePosixPath:
    path = PurePosixPath(name.replace("\\", "/"))
    if path.is_absolute() or ".." in path.parts or not path.parts or ":" in path.parts[0]:
        raise CorpusError(f"unsafe path in the archive: {name!r}")
    return path


def arcforge(arguments: argparse.Namespace) -> str:
    for candidate in (getattr(arguments, "arcforge", None), os.environ.get("HIEWBIE_ARCFORGE"),
                      shutil.which("arcforge-cli"), shutil.which("arcforge")):
        if candidate and Path(candidate).is_file():
            return str(candidate)
    raise CorpusError("RAR archives need arcforge-cli from https://github.com/stokaro/arcforge; "
                      "pass --arcforge PATH or set HIEWBIE_ARCFORGE")


def unpack_rar(archive: Path, target: Path, tool: str) -> None:
    result = subprocess.run([tool, "extract", str(archive), "--output", str(target), "--json"],
                            capture_output=True, timeout=300, check=False)
    if result.returncode != 0:
        tail = (result.stderr or result.stdout).decode("utf-8", "replace").strip()[-400:]
        raise CorpusError(f"arcforge-cli could not unpack {archive.name}: {tail}")
    report = json.loads(result.stdout)
    status = report.get("data", {}).get("result", report.get("data", {})).get("status")
    if status not in (None, "completed"):
        raise CorpusError(f"arcforge-cli reported {status} for {archive.name}")


def unpack(arguments: argparse.Namespace, archive: Path, data: bytes, target: Path) -> None:
    if target.exists():
        shutil.rmtree(target)
    target.parent.mkdir(parents=True, exist_ok=True)
    if archive_format(data) == "zip":
        target.mkdir()
        unpack_zip(data, target)
    else:
        # arcforge-cli makes the folder and refuses one that exists.
        unpack_rar(archive, target, arcforge(arguments))
    files = [path for path in target.rglob("*") if path.is_file() or path.is_symlink()]
    if any(path.is_symlink() for path in files):
        raise CorpusError("the archive holds a link")
    if len(files) > FILES_LIMIT:
        raise CorpusError(f"{len(files)} files in the archive")


def describe_files(target: Path) -> tuple[list[dict], list[dict], list[str], str]:
    """Lists the unpacked files, the modules among them, the documents and the license."""
    files, modules, documents, licenses = [], [], [], []
    for path in sorted(target.rglob("*"), key=lambda item: item.as_posix().lower()):
        if not path.is_file():
            continue
        relative = path.relative_to(target).as_posix()
        data = path.read_bytes()
        if len(data) > FILE_LIMIT:
            raise CorpusError(f"{relative} is larger than {FILE_LIMIT} bytes")
        kind = "file"
        if data[:2] == b"MZ":
            try:
                details = inspect_module(data)
            except CorpusError as error:
                details = {"error": str(error)}
            if details.get("hem_entry"):
                kind = "module"
            elif details.get("dll"):
                kind = "companion"
            else:
                kind = "program"
            modules.append({"path": relative, "kind": kind, **details})
        elif path.suffix.lower() in DOCUMENT_SUFFIXES or path.name.lower().startswith("readme"):
            kind = "document"
            documents.append(relative)
        match = LICENSE_TEXT.search(data) if kind == "document" else None
        named = f": {match.group(0).decode('latin-1')}" if match else ""
        if LICENSE_NAME.match(path.name):
            licenses.append(f"{relative}{named}")
        elif match:
            licenses.append(f"{relative} mentions {match.group(0).decode('latin-1')}")
        files.append({"path": relative, "size": len(data), "sha256": sha256(data), "kind": kind})
    if not any(module["kind"] == "module" for module in modules):
        raise CorpusError("no file exports Hem_Load")
    return files, modules, documents, "; ".join(licenses) if licenses else "none found"


# ---------------------------------------------------------------- commands


ABOUT_VERSION = re.compile(r"\bv(?:er(?:sion)?)?\.?\s*([0-9]+\.[0-9]+[a-z]?)", re.IGNORECASE)


def reported_modules() -> dict[str, dict]:
    """What each module said about itself to the native helper, by SHA-256."""
    found = {}
    for path in EVIDENCE:
        if not path.is_file():
            continue
        for scenario in json.loads(path.read_text(encoding="utf-8")).get("scenarios", []):
            module = (scenario.get("report") or {}).get("module")
            if not module or module.get("sha256") in found:
                continue
            about = module.get("about") or []
            versions = [match.group(1) for line in about for match in ABOUT_VERSION.finditer(line)]
            found[module["sha256"]] = {
                "name": module.get("name"), "version": module.get("version"), "sdk": module.get("sdk"),
                "about": about, "about_version": versions[0] if versions else None,
                "source": path.relative_to(ROOT).as_posix(),
            }
    return found


def load_manifest() -> dict:
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    ids = [variant["id"] for variant in manifest["variants"]]
    if len(ids) != len(set(ids)):
        raise SystemExit("the manifest repeats a variant id")
    return manifest


def selected(manifest: dict, arguments: argparse.Namespace) -> list[dict]:
    wanted = set(arguments.variant or [])
    unknown = wanted - {variant["id"] for variant in manifest["variants"]}
    if unknown:
        raise SystemExit(f"unknown variants: {', '.join(sorted(unknown))}")
    return [variant for variant in manifest["variants"] if not wanted or variant["id"] in wanted]


def archive_path(cache: Path, variant: dict, name: str | None = None) -> Path:
    return cache / "archives" / variant["id"] / (name or variant["archive"]["name"])


def from_mirror(arguments: argparse.Namespace, variant: dict) -> bytes | None:
    """The pinned archive from the mirror, or None when the mirror lacks it."""
    mirror = getattr(arguments, "mirror", None)
    pinned = variant.get("archive")
    if not mirror or not pinned:
        return None
    path = mirror / "archives" / variant["id"] / pinned["name"]
    if not path.is_file():
        return None
    data = path.read_bytes()
    if sha256(data) != pinned["sha256"]:
        raise CorpusError(f"the mirror's {path.name} does not match its pin")
    return data


def source_host(variant: dict) -> str | None:
    return urllib.parse.urlsplit(variant["url"]).hostname


def timed_out(error: Exception) -> bool:
    # urlopen wraps connection errors in URLError. A read can time out directly.
    return isinstance(getattr(error, "reason", error), TimeoutError)


def download_for_replay(variant: dict) -> tuple[bytes, str]:
    """Retry one socket timeout before abandoning a required replay."""
    url = variant["url"]
    try:
        return download(url)
    except OSError as error:
        if not timed_out(error):
            raise
        print(f"{variant['id']}: download from {source_host(variant)} timed out. Retrying once.", file=sys.stderr)
    time.sleep(2)
    return download(url)


def fetch(arguments: argparse.Namespace, manifest: dict) -> list[str]:
    errors = []
    fail_fast = getattr(arguments, "fail_fast", False)
    unreachable = set()
    for variant in selected(manifest, arguments):
        # A replay needs every archive. Avoid another timeout for each URL on a failed host.
        if fail_fast and errors:
            break
        pinned = variant.get("archive")
        cached = archive_path(arguments.cache, variant) if pinned else None
        if cached and cached.is_file() and not arguments.refresh:
            print(f"{variant['id']}: cached")
            continue
        if getattr(arguments, "offline", False):
            try:
                data = from_mirror(arguments, variant)
            except CorpusError as error:
                errors.append(f"{variant['id']}: {error}")
                continue
            if data is None:
                errors.append(f"{variant['id']}: not in the mirror")
                continue
            cached.parent.mkdir(parents=True, exist_ok=True)
            cached.write_bytes(data)
            print(f"{variant['id']}: taken from the mirror")
            continue
        try:
            # The mirror can replace every archive of a dead host, but only without a timeout for each.
            if source_host(variant) in unreachable:
                raise CorpusError("timed out earlier in this run")
            data, name = download_for_replay(variant) if fail_fast else download(variant["url"])
        except (CorpusError, OSError) as error:
            if fail_fast and timed_out(error):
                unreachable.add(source_host(variant))
            try:
                kept = from_mirror(arguments, variant)
            except CorpusError as mirror_error:
                errors.append(f"{variant['id']}: {error}; {mirror_error}")
                continue
            if kept is None:
                source = f"{source_host(variant)}: " if fail_fast else ""
                errors.append(f"{variant['id']}: {source}{error}")
                continue
            cached.parent.mkdir(parents=True, exist_ok=True)
            cached.write_bytes(kept)
            print(f"{variant['id']}: warning: {variant['url']} failed ({error}); taken from the mirror")
            continue
        if pinned and sha256(data) == pinned["sha256"]:
            cached.parent.mkdir(parents=True, exist_ok=True)
            cached.write_bytes(data)
            print(f"{variant['id']}: downloaded, matches its pin")
            continue
        target = archive_path(arguments.cache, variant, (pinned or {}).get("name", name) + ".new")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        if pinned:
            errors.append(f"{variant['id']}: {variant['url']} now serves {len(data)} bytes with SHA-256 "
                          f"{sha256(data)}, not the pinned {pinned['sha256']}; kept as {target.name}. "
                          "Run pin to accept it")
            try:
                kept = None if cached.is_file() else from_mirror(arguments, variant)
            except CorpusError as error:
                errors.append(f"{variant['id']}: {error}")
                kept = None
            if kept is not None:
                cached.write_bytes(kept)
                print(f"{variant['id']}: the pinned archive is taken from the mirror")
        else:
            errors.append(f"{variant['id']}: not pinned yet; downloaded {name} as {target.name}. Run pin")
    return errors


def prepare(arguments: argparse.Namespace, manifest: dict) -> list[str]:
    errors, prepared = [], []
    for variant in selected(manifest, arguments):
        try:
            pinned = variant.get("archive")
            if not pinned:
                raise CorpusError("not pinned; run fetch and pin")
            archive = archive_path(arguments.cache, variant)
            if not archive.is_file():
                raise CorpusError(f"{archive} is missing; run fetch")
            data = archive.read_bytes()
            if sha256(data) != pinned["sha256"]:
                raise CorpusError(f"{archive.name} does not match its pinned SHA-256")
            target = arguments.cache / "variants" / variant["id"]
            unpack(arguments, archive, data, target)
            files, *_ = describe_files(target)
            expected = {entry["path"]: entry["sha256"] for entry in variant["files"]}
            found = {entry["path"]: entry["sha256"] for entry in files}
            if found != expected:
                different = sorted(path for path in expected.keys() | found.keys()
                                   if expected.get(path) != found.get(path))
                raise CorpusError(f"unpacked files differ from the manifest: {', '.join(different)}")
            prepared.append({
                "id": variant["id"],
                "plugin": variant["plugin"],
                "support": variant["support"],
                "folder": target.relative_to(arguments.cache).as_posix(),
                "modules": [module["path"] for module in variant["modules"] if module["kind"] == "module"],
                "companions": [module["path"] for module in variant["modules"] if module["kind"] == "companion"],
            })
            print(f"{variant['id']}: prepared")
        except (CorpusError, OSError, json.JSONDecodeError, zipfile.BadZipFile) as error:
            errors.append(f"{variant['id']}: {error}")
    (arguments.cache / "prepared.json").write_text(
        json.dumps({"manifest": MANIFEST.relative_to(ROOT).as_posix(), "variants": prepared,
                    "errors": errors}, indent=2) + "\n", encoding="utf-8")
    return errors


def pin(arguments: argparse.Namespace, manifest: dict) -> list[str]:
    errors = []
    reported = reported_modules()
    for variant in selected(manifest, arguments):
        folder = arguments.cache / "archives" / variant["id"]
        candidates = sorted(folder.glob("*.new")) if folder.is_dir() else []
        try:
            if len(candidates) > 1:
                raise CorpusError(f"{len(candidates)} new archives in {folder}")
            if candidates:
                source = candidates[0]
            elif variant.get("archive") and archive_path(arguments.cache, variant).is_file():
                source = archive_path(arguments.cache, variant)
            else:
                raise CorpusError("nothing downloaded; run fetch")
            data = source.read_bytes()
            target = arguments.cache / "variants" / variant["id"]
            unpack(arguments, source, data, target)
            files, modules, documents, license_text = describe_files(target)
            # Only an archive that unpacked replaces the pinned one.
            accepted = source.with_name(source.name.removesuffix(".new"))
            if accepted != source:
                for old in folder.iterdir():
                    if old != source:
                        old.unlink()
                source.rename(accepted)
            variant["archive"] = {"name": accepted.name, "format": archive_format(data), "size": len(data),
                                  "sha256": sha256(data)}
            variant["files"] = files
            for module in modules:
                digest = next(entry["sha256"] for entry in files if entry["path"] == module["path"])
                module["reported"] = reported.get(digest)
            variant["modules"] = modules
            variant["documents"] = documents
            variant["license"] = license_text
            print(f"{variant['id']}: pinned {accepted.name}")
        except (CorpusError, OSError) as error:
            errors.append(f"{variant['id']}: {error}")
    MANIFEST.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return errors


MIRROR_README = """# Mirror of the hiewbie HEM corpus archives

The archives of the HEM corpus as their sources served them when they were
pinned. hiewbie's `scripts/hem_corpus.py fetch --mirror DIR` falls back to
this folder when a source fails, and `--offline` reads only from here; the
SHA-256 pins in hiewbie's `docs/evidence/hem/corpus.json` decide in both
cases. `sources.json` lists each archive with its source and license.

The files are third-party. Most carry no license that allows redistribution,
so this mirror stays private. It is written by `hem_corpus.py mirror`.
"""


def mirror(arguments: argparse.Namespace, manifest: dict) -> list[str]:
    errors = []
    output: Path = arguments.output
    sources = []
    for variant in selected(manifest, arguments):
        pinned = variant.get("archive")
        if not pinned:
            errors.append(f"{variant['id']}: not pinned")
            continue
        cached = archive_path(arguments.cache, variant)
        if not cached.is_file() or sha256(cached.read_bytes()) != pinned["sha256"]:
            errors.append(f"{variant['id']}: the cache lacks the pinned archive; run fetch")
            continue
        target = output / "archives" / variant["id"] / pinned["name"]
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(cached, target)
        sources.append({key: variant.get(key) for key in ("id", "plugin", "name", "author", "url", "support",
                                                          "license")} | {"archive": pinned})
    output.mkdir(parents=True, exist_ok=True)
    (output / "sources.json").write_text(json.dumps({"variants": sources}, indent=2, ensure_ascii=False) + "\n",
                                         encoding="utf-8")
    (output / "README.md").write_text(MIRROR_README, encoding="utf-8")
    print(f"{len(sources)} archives in {output}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    for name, text in (("fetch", "download the archives (network)"),
                       ("prepare", "check and unpack the cached archives"),
                       ("pin", "accept the cached archives and rewrite the measured manifest fields"),
                       ("mirror", "copy the pinned archives into a mirror folder")):
        command = commands.add_parser(name, help=text)
        command.add_argument("--cache", type=Path, default=CACHE)
        command.add_argument("--variant", action="append", help="limit to this variant id")
        if name == "fetch":
            command.add_argument("--refresh", action="store_true",
                                 help="download every archive again and compare it with its pin")
            command.add_argument("--fail-fast", action="store_true",
                                 help="retry one timeout per download and stop at the first unresolved error")
            command.add_argument("--mirror", type=Path, help="a mirror folder to fall back to")
            command.add_argument("--offline", action="store_true", help="take the archives only from the mirror")
        elif name == "mirror":
            command.add_argument("--output", type=Path, required=True)
        else:
            command.add_argument("--arcforge", help="path of arcforge-cli, for RAR archives")
    arguments = parser.parse_args()
    manifest = load_manifest()
    if getattr(arguments, "offline", False) and not arguments.mirror:
        parser.error("--offline needs --mirror")
    errors = {"fetch": fetch, "prepare": prepare, "pin": pin, "mirror": mirror}[arguments.command](
        arguments, manifest)
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
