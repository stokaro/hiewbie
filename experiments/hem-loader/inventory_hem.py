#!/usr/bin/env python3
"""Inventory verified public HEM archives without loading any of their code."""

import argparse
from collections import Counter
import hashlib
from io import BytesIO
import json
from pathlib import Path
import subprocess
import sys
from zipfile import BadZipFile, ZipFile


PEFILE_VERSION = "2024.8.26"
MAX_ARCHIVE_BYTES = 4 << 20
MAX_MEMBER_BYTES = 8 << 20
MAX_ARCHIVE_ENTRIES = 256
MAX_MANIFEST_BYTES = 64 << 10
MAX_ARTIFACTS = 32
PE_DEADLINE_SECONDS = 10
DIRECTORIES = {
    "exports": (0, "DIRECTORY_ENTRY_EXPORT"),
    "imports": (1, "DIRECTORY_ENTRY_IMPORT"),
    "base_relocations": (5, "DIRECTORY_ENTRY_BASERELOC"),
    "tls": (9, None),
    "delay_imports": (13, "DIRECTORY_ENTRY_DELAY_IMPORT"),
    "clr": (14, None),
}
RELOC_TYPES = {0: "ABSOLUTE", 1: "HIGH", 2: "LOW", 3: "HIGHLOW", 4: "HIGHADJ", 10: "DIR64"}


def read_bounded(stream, limit):
    data = stream.read(limit + 1)
    if not data or len(data) > limit:
        raise ValueError(f"expected 1 through {limit} bytes")
    return data


def verify(data, expected):
    if len(data) != expected["bytes"] or hashlib.sha256(data).hexdigest() != expected["sha256"]:
        raise ValueError("size or SHA-256 differs from the public input manifest")


def checked_member(archive, member):
    matches = [item for item in archive.infolist() if item.filename == member["path"]]
    if len(matches) != 1 or matches[0].is_dir():
        raise ValueError("member must have a unique exact ZIP path")
    if not 0 < matches[0].file_size <= MAX_MEMBER_BYTES:
        raise ValueError("member exceeds the PE size limit")
    with archive.open(matches[0]) as stream:
        data = read_bounded(stream, MAX_MEMBER_BYTES)
    verify(data, member)
    return data


def printable(raw):
    return None if raw is None else raw.decode("ascii", errors="backslashreplace")


def imports(parsed):
    return [
        {
            "library": printable(descriptor.dll),
            "names": [
                printable(item.name) for item in descriptor.imports if not item.import_by_ordinal
            ],
            "ordinals": [item.ordinal for item in descriptor.imports if item.import_by_ordinal],
        }
        for descriptor in parsed
    ]


def inspect_pe(data):
    import pefile

    if pefile.__version__ != PEFILE_VERSION:
        raise ValueError(f"inventory requires pefile {PEFILE_VERSION}")
    try:
        pe = pefile.PE(data=data, fast_load=True)
        pe.parse_data_directories([index for index, attribute in DIRECTORIES.values() if attribute])
    except pefile.PEFormatError as error:
        raise ValueError(f"invalid PE: {error}") from error

    header = pe.OPTIONAL_HEADER
    directories = {}
    for kind, (index, attribute) in DIRECTORIES.items():
        if index >= len(header.DATA_DIRECTORY):
            directories[kind] = {"rva": 0, "size": 0, "status": "absent"}
            continue
        entry = header.DATA_DIRECTORY[index]
        present = bool(entry.VirtualAddress or entry.Size)
        status = "absent"
        if present:
            status = "header-marker" if attribute is None else "unparsed"
            if attribute is not None and hasattr(pe, attribute):
                status = "parsed"
        directories[kind] = {"rva": entry.VirtualAddress, "size": entry.Size, "status": status}

    export_table = getattr(pe, "DIRECTORY_ENTRY_EXPORT", None)
    relocations = Counter(
        RELOC_TYPES.get(entry.type, str(entry.type))
        for block in getattr(pe, "DIRECTORY_ENTRY_BASERELOC", [])
        for entry in block.entries
    )
    return {
        "machine": pe.FILE_HEADER.Machine,
        "optional_magic": header.Magic,
        "is_dll": pe.is_dll(),
        "loader_entry_rva": header.AddressOfEntryPoint,
        "preferred_image_start": header.ImageBase,
        "preferred_image_end_exclusive": header.ImageBase + header.SizeOfImage,
        "image_size": header.SizeOfImage,
        "subsystem": header.Subsystem,
        "sections": [
            {
                "name": printable(section.Name.rstrip(b"\0")),
                "rva": section.VirtualAddress,
                "virtual_size": section.Misc_VirtualSize,
                "file_offset": section.PointerToRawData,
                "file_size": section.SizeOfRawData,
                "characteristics": section.Characteristics,
                "permissions": [
                    permission
                    for permission, bit in (
                        ("read", 0x40000000), ("write", 0x80000000), ("execute", 0x20000000)
                    )
                    if section.Characteristics & bit
                ],
            }
            for section in pe.sections
        ],
        "directories": directories,
        "imports": imports(getattr(pe, "DIRECTORY_ENTRY_IMPORT", [])),
        "delay_imports": imports(getattr(pe, "DIRECTORY_ENTRY_DELAY_IMPORT", [])),
        "exports": [
            {
                "name": printable(item.name),
                "ordinal": item.ordinal,
                "rva": item.address,
                "forwarder": printable(item.forwarder),
            }
            for item in (export_table.symbols if export_table else [])
        ],
        "base_relocation_types": dict(sorted(relocations.items())),
        "parser_warning_count": len(pe.get_warnings()),
    }


def inspect_worker(data):
    result = subprocess.run(
        [sys.executable, str(Path(__file__).resolve()), "--inspect-pe"],
        input=data,
        capture_output=True,
        timeout=PE_DEADLINE_SECONDS,
    )
    if result.returncode:
        detail = result.stderr[:1024].decode("utf-8", errors="replace").strip()
        raise ValueError(detail or f"PE parser exited {result.returncode}")
    return json.loads(result.stdout)


def build_inventory(manifest, directory):
    sources = manifest["archives"]
    artifact_count = sum(len(row["members"]) for row in sources)
    if manifest["schema_version"] != 1 or not 1 <= artifact_count <= MAX_ARTIFACTS:
        raise ValueError("unsupported manifest version or artifact count")
    archives = []
    for source in sources:
        filename = source["filename"]
        if Path(filename).name != filename:
            raise ValueError("archive filename must be a basename")
        with (directory / filename).open("rb") as stream:
            raw = read_bounded(stream, MAX_ARCHIVE_BYTES)
        verify(raw, source)
        members = []
        with ZipFile(BytesIO(raw)) as archive:
            if len(archive.infolist()) > MAX_ARCHIVE_ENTRIES:
                raise ValueError(f"{filename}: too many ZIP entries")
            for member in source["members"]:
                try:
                    pe = inspect_worker(checked_member(archive, member))
                except (ValueError, BadZipFile, subprocess.TimeoutExpired) as error:
                    raise ValueError(f"{filename} / {member['path']}: {error}") from error
                members.append({**member, "pe": pe})
        archives.append({**source, "members": members})
    return {
        "schema_version": 1,
        "parser": f"pefile {PEFILE_VERSION}",
        "evidence": "Static PE metadata only. Catalog classifications describe intended use; dynamic calls were not measured by this command.",
        "archives": archives,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive_directory", type=Path, nargs="?")
    parser.add_argument("--inspect-pe", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    try:
        if args.inspect_pe:
            result = inspect_pe(read_bounded(sys.stdin.buffer, MAX_MEMBER_BYTES))
        else:
            if args.archive_directory is None:
                parser.error("archive_directory is required")
            with Path(__file__).with_name("inventory-inputs.json").open("rb") as stream:
                manifest = json.loads(read_bounded(stream, MAX_MANIFEST_BYTES))
            result = build_inventory(manifest, args.archive_directory)
        print(json.dumps(result, indent=2, sort_keys=True))
    except (OSError, ValueError, BadZipFile, ModuleNotFoundError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
