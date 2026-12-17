#!/usr/bin/env python3
"""Prepare and replay every exact portable HEM qualification profile.

Qualification is evidence, not an admission list.  This script runs immutable
public artifacts through the same generic restricted runtime used by
best-effort modules, checks one complete scenario per artifact, and compares
the reached HEM and Win32 operations with the reviewed baseline.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
import zlib
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_hem_qualification_trace as trace_check
import hem_catalog_cases as catalog
import hem_portable_hiew_reference as hiew_reference
import hem_windows_reference as reference

ROOT = Path(__file__).resolve().parents[1]
RECORD = ROOT / "docs/evidence/hem/portable-qualified-traces.json"
HELPER_RECORD = ROOT / "docs/evidence/hem/windows-helper-reference.json"
RESOURCE_PROFILES = {
    "portable-default-v1": {
        "module_bytes": 16 << 20,
        "total_module_bytes": 64 << 20,
        "module_count": 9,
        "memory_bytes": 64 << 20,
    },
}
VARIANTS = (
    *dict.fromkeys(case.variant for case in catalog.CASES.values()),
    "dosprog-crack",
    "dosprog-goto",
    "dosprog-block",
    "dosprog-bl-md5",
    "dosprog-mbytes2",
    "dosprog-kbd-cyr",
    "dosprog-cursor",
    "dosprog-pe-split",
    "dosprog-pe-win9x",
    "taviso-kiewtai",
    "hiew-sdk-samples",
    "dosprog-bl-file",
    "dosprog-locate",
    "merces-copyas",
    "merces-hashes",
    "svd-copyas",
    "svd-hashes",
    "svd-keyhelp",
    "taviso-hiewkey",
    "dosprog-pe-tail",
    "dosprog-pe-time",
    "dosprog-pe-rwe",
    "dosprog-pe-tails",
    "dosprog-pe-hints",
    "dosprog-pe-ovl",
    "dosprog-pe-aslr",
)
ARCHIVES = {
    "PeEntryPointHere.hem": (
        "https://www.hiew.ru/files/PeEntryPointHere105.zip",
        "d823be6a639e3149def16354e371e91f8645d7e2d8e5a495c77fa9f416d097b9",
        "PeEntryPointHere.hem",
    ),
    "XorBlock.hem": (
        "https://www.hiew.ru/files/XorBlock.zip",
        "de07497910d3cac2687b15864392369928095608c21bba1d09c53f271ae3bced",
        "XorBlock.hem",
    ),
}


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def svd_hashes_values(data: bytes) -> dict[str, str]:
    return {
        "crc32": f"{zlib.crc32(data):08X}",
        "md5": hashlib.md5(data).hexdigest(),
        "sha1": hashlib.sha1(data).hexdigest(),
        "sha256": sha256(data),
    }


def kiewtai_pe() -> bytes:
    """The small two-section PE32 fixture used by the Kiewtai regressions."""
    image = bytearray(0xA00)
    image[0:2] = b"MZ"
    struct.pack_into("<I", image, 0x3C, 0x80)
    image[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", image, 0x84, 0x014C, 2, 0, 0, 0, 0xE0, 0x0102)
    optional = 0x98
    struct.pack_into("<H", image, optional, 0x010B)
    for at, value in ((4, 0x400), (16, 0x1000), (20, 0x1000), (28, 0x0040_0000),
                      (32, 0x1000), (36, 0x200), (40, 6), (48, 6), (56, 0x3000),
                      (60, 0x400), (92, 16)):
        struct.pack_into("<I", image, optional + at, value)
    struct.pack_into("<H", image, optional + 68, 3)
    sections = optional + 0xE0
    for index, (name, virtual, address, size, offset, flags) in enumerate((
        (b".text\0\0\0", 0x300, 0x1000, 0x400, 0x400, 0x6000_0020),
        (b".rdata\0\0", 0x100, 0x2000, 0x200, 0x800, 0x4000_0040),
    )):
        at = sections + 40 * index
        image[at:at + 8] = name
        struct.pack_into("<IIII", image, at + 8, virtual, address, size, offset)
        struct.pack_into("<I", image, at + 36, flags)
    return bytes(image)


def fetch(url: str, expected: str, path: Path) -> None:
    if path.is_file() and sha256(path.read_bytes()) == expected:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(url, timeout=120) as response:
        data = response.read()
    if sha256(data) != expected:
        raise SystemExit(f"{url}: downloaded SHA-256 does not match the pinned archive")
    path.write_bytes(data)


def prepare(cache: Path, arcforge: Path | None) -> None:
    modules = cache / "qualification-modules"
    modules.mkdir(parents=True, exist_ok=True)
    for output, (url, digest, member) in ARCHIVES.items():
        archive = cache / "qualification-archives" / Path(url).name
        fetch(url, digest, archive)
        with zipfile.ZipFile(archive) as bundle:
            data = bundle.read(member)
        (modules / output).write_bytes(data)
    base = ["python3", str(ROOT / "scripts/hem_corpus.py")]
    selected = [item for variant in VARIANTS for item in ("--variant", variant)]
    subprocess.run([*base, "fetch", "--cache", str(cache), *selected], check=True)
    command = [*base, "prepare", "--cache", str(cache), *selected]
    if arcforge is not None:
        command += ["--arcforge", str(arcforge)]
    subprocess.run(command, check=True)


@dataclass(frozen=True)
class Profile:
    name: str
    description: str
    modules: tuple[tuple[str, Path], ...]
    arguments: tuple[str, ...]
    input_name: str
    resource_profile: str = "portable-default-v1"


def profiles(cache: Path) -> tuple[Profile, ...]:
    variants = cache / "variants"
    fixed = cache / "qualification-modules"
    return (
        Profile("hiew-pe-entry-point-here", "accept setting the PE entry point at file offset 500",
                (("PeEntryPointHere.hem", fixed / "PeEntryPointHere.hem"),),
                ("--mode", "code", "--offset", "500", "--hem-answer", "y"), "pe.exe"),
        Profile("hiew-xor-block", "XOR the marked block by FF",
                (("XorBlock.hem", fixed / "XorBlock.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "hex:FF"), "data.bin"),
        Profile("dosprog-goto-pe-header", "select the PE header from GOTO's menu",
                (("GOTO.HEM", variants / "dosprog-goto/GOTO.HEM"),),
                ("--mode", "code", "--hem-answer", "2"), "pe.exe"),
        Profile("dosprog-block-xor", "XOR the marked block by 5A",
                (("BLOCK.HEM", variants / "dosprog-block/BLOCK.HEM"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "1",
                 "--hem-answer", "hex:5A"), "data.bin"),
        Profile("dosprog-block-md5", "calculate MD5 for the marked block",
                (("BL_MD5.HEM", variants / "dosprog-bl-md5/BL_MD5.HEM"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "Esc"), "data.bin"),
        Profile("dosprog-mbytes2-c", "copy the marked block as C bytes",
                (("MBYTES2.HEM", variants / "dosprog-mbytes2/MBYTES2.HEM"),),
                ("--mode", "hex", "--extension-block", "0:40", "--hem-answer", "1",
                 "--hem-answer", "1"), "data.bin"),
        Profile("dosprog-kbd-cyr-switch", "replace ReadConsoleInputA and turn F into the Cyrillic byte",
                (("KBD_CYR.HEM", variants / "dosprog-kbd-cyr/KBD_CYR.HEM/KBD_CYR.HEM"),),
                ("--mode", "hex", "--hem-answer", "1"), "data.bin"),
        Profile("dosprog-cursor-enable", "replace WriteConsoleOutputW and recolor the cursor row",
                (("cursor.HEM", variants / "dosprog-cursor/cursor.HEM"),),
                ("--mode", "hex", "--hem-answer", "1"), "data.bin"),
        Profile("dosprog-crack", "compare two files and write the three-byte difference report",
                (("CRACK.HEM", variants / "dosprog-crack/crack.hem"),),
                ("--mode", "hex", "--hem-answer", "text:orig.bin", "--hem-answer",
                 "text:orig.bin.CRK", "--hem-answer", "text:Differences between orig.bin and data.bin",
                 "--hem-answer", "Esc"), "data.bin"),
        Profile("dosprog-pe-split", "split PE32 into six sibling output files",
                (("PE_SPLIT.HEM", variants / "dosprog-pe-split/PE_SPLIT.HEM"),),
                ("--mode", "code", "--hem-answer", "1", "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-win9x", "set PE32 OS and subsystem versions to 1 and 4; decline and deny writes",
                (("PE_WIN9X.HEM", variants / "dosprog-pe-win9x/PE_WIN9X.HEM"),),
                ("--mode", "code", "--hem-answer", "Enter", "--hem-answer", "Esc"), "pe.exe"),
        Profile("taviso-kiewtai-pe", "MicrosoftPe parser over the generated two-section PE32 input",
                (("kiewtai.hem", variants / "taviso-kiewtai/kiewtai.hem"),),
                ("--mode", "hex", "--hem-answer", "69", "--hem-answer", "Esc",
                 "--hem-answer", "Esc", "--hem-answer", "Esc"), "kiewtai.exe"),
        Profile("hiew-sdk-hem2hem", "Sample1 calls Sample2 through Hem2Hem",
                (("Sample1.hem", variants / "hiew-sdk-samples/Compliled/Sample1.hem"),
                 ("Sample2.hem", variants / "hiew-sdk-samples/Compliled/Sample2.hem")),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "4",
                 "--hem-answer", "Enter"), "data.bin"),
        Profile("dosprog-bl-file", "write the 64 marked bytes to the named sibling file",
                (("BL_FILE.HEM", variants / "dosprog-bl-file/BL_FILE.HEM"),),
                ("--mode", "hex", "--extension-block", "0:40",
                 "--hem-answer", "text:00000000"), "data.bin"),
        Profile("dosprog-locate", "save file offset 20 and a comment to Locate.txt",
                (("locate.HEM", variants / "dosprog-locate/locate.HEM"),),
                ("--mode", "hex", "--offset", "20", "--hem-answer", "2",
                 "--hem-answer", "text:hiewbie probe"), "data.bin"),
        Profile("merces-copyas-block", "copy the marked block as space-separated hex",
                (("CopyAs.hem", variants / "merces-copyas/hem-copyas/CopyAs.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "2"),
                "data.bin"),
        Profile("merces-hashes-block", "show four hashes of bytes 10 through 1F",
                (("Hashes_200.hem", variants / "merces-hashes/hem-hashes/Hashes_200.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "Esc"),
                "data.bin"),
        Profile("merces-hashes-copy-row", "copy the selected CRC-32 value",
                (("Hashes_200.hem", variants / "merces-hashes/hem-hashes/Hashes_200.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "F5"),
                "data.bin"),
        Profile("merces-hashes-copy-all", "copy all four hash values",
                (("Hashes_200.hem", variants / "merces-hashes/hem-hashes/Hashes_200.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "F6"),
                "data.bin"),
        Profile("merces-hashes-file", "show four hashes of the complete generated PE32 file",
                (("Hashes_200.hem", variants / "merces-hashes/hem-hashes/Hashes_200.hem"),),
                ("--mode", "code", "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-tail", "identify the first PE32 section tail at file offset 704",
                (("PE_TAIL.hem", variants / "dosprog-pe-tail/PE_TAIL!.HEM"),),
                ("--mode", "code", "--offset", "704", "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-time", "set PE32 file time from its link timestamp",
                (("PE_TIME.HEM", variants / "dosprog-pe-time/PE_TIME.HEM"),),
                ("--mode", "code", "--hem-answer", "1", "--hem-answer", "Enter",
                 "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-rwe", "set all four PE32 section flags for read, write, and execute",
                (("PE_RWE.HEM", variants / "dosprog-pe-rwe/PE_RWE.HEM"),),
                ("--mode", "code", "--hem-answer", "Enter", "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-tails", "align all four PE32 section virtual sizes to their raw sizes",
                (("PE_TAILS.HEM", variants / "dosprog-pe-tails/PE_TAILS.HEM"),),
                ("--mode", "code", "--hem-answer", "Enter", "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-hints", "correct PE32 import hints to the emulated kernel32 export indices",
                (("PE_HINTS.HEM", variants / "dosprog-pe-hints/PE_HINTS.HEM"),),
                ("--mode", "code", "--hem-answer", "Enter", "--hem-answer", "Esc"), "pe.exe"),
        Profile("dosprog-pe-ovl-goto", "navigate to the 64-byte PE32 overlay",
                (("PE_OVL.HEM", variants / "dosprog-pe-ovl/PE_OVL.HEM"),),
                ("--mode", "hex", "--hem-answer", "4"), "pe-ovl.exe"),
        Profile("dosprog-pe-ovl-save", "save the 64-byte PE32 overlay to a sibling file",
                (("PE_OVL.HEM", variants / "dosprog-pe-ovl/PE_OVL.HEM"),),
                ("--mode", "hex", "--hem-answer", "3", "--hem-answer", "Enter"), "pe-ovl.exe"),
        Profile("dosprog-pe-ovl-strip", "stage removal of the 64-byte PE32 overlay",
                (("PE_OVL.HEM", variants / "dosprog-pe-ovl/PE_OVL.HEM"),),
                ("--mode", "hex", "--hem-answer", "1"), "pe-ovl.exe"),
        Profile("dosprog-pe-aslr", "set the PE32 Relocations Stripped flag",
                (("PE_ASLR.HEM", variants / "dosprog-pe-aslr/PE_ASLR.HEM"),),
                ("--mode", "code", "--hem-answer", "Enter", "--hem-answer", "Esc"), "pe.exe"),
        Profile("svd-hashes-block", "show four hashes of bytes 10 through 1F",
                (("hashes.hem", variants / "svd-hashes/hashes.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "Esc"), "data.bin"),
        Profile("svd-hashes-file", "show four hashes of the complete generated PE32 file",
                (("hashes.hem", variants / "svd-hashes/hashes.hem"),),
                ("--mode", "code", "--hem-answer", "Esc"), "pe.exe"),
        Profile("svd-copyas-block", "copy bytes 10 through 1F as C bytes",
                (("copyas.hem", variants / "svd-copyas/copyas.hem"),),
                ("--mode", "hex", "--extension-block", "10:20", "--hem-answer", "4"), "data.bin"),
        Profile("svd-keyhelp-file-history", "inject Ctrl+Backspace to open file history",
                (("keyhelp.hem", variants / "svd-keyhelp/keyhelp.hem"),),
                ("--mode", "hex", "--hem-answer", "2"), "data.bin"),
        Profile("taviso-hiewkey-file-history", "inject Ctrl+Backspace to open file history",
                (("keyhelp.hem", variants / "taviso-hiewkey/keyhelp.hem"),),
                ("--mode", "hex", "--hem-answer", "2"), "data.bin"),
        *(Profile(case.name, case.description,
                  ((case.module, variants / case.variant / case.module),),
                  case.arguments, case.input_name) for case in catalog.CASES.values()),
    )


def require_clean_teardown(profile_name: str, report: dict) -> None:
    notes = report.get("notes") or []
    if notes:
        raise ValueError(f"{profile_name}: portable child did not unload cleanly: {notes}")


def validate(profile: Profile, report: dict, work: Path) -> None:
    if case := catalog.CASES.get(profile.name):
        source = (work / case.input_name).read_bytes()
        output = work / "catalog-copy.bin"
        checks = catalog.observations(case, report, output.read_bytes() if output.exists() else None,
                                      sha256(source), report.get("clipboard"))
        notes = ["the module wrote the bytes that were already there"] if case.answer == "hex:00" else []
        if (report.get("module", {}).get("portable_status", {}).get("status") != "Qualified"
                or report.get("portable_resources") != RESOURCE_PROFILES[profile.resource_profile]
                or report.get("notes") != notes):
            raise ValueError(f"{profile.name}: unexpected identity, resource limits or notes: {report.get('notes')}")
        for name, passed, detail in checks:
            if not passed:
                raise ValueError(f"{profile.name}: {name}: {detail}")
        return
    if report.get("error") or not isinstance(report.get("result"), int) or report["result"] < 0:
        raise ValueError(f"{profile.name}: module failed: {report.get('error')!r}")
    if profile.name in ("dosprog-pe-rwe", "dosprog-pe-tails", "dosprog-pe-hints", "dosprog-pe-aslr",
                        "dosprog-pe-ovl-goto", "dosprog-pe-ovl-save", "dosprog-pe-ovl-strip",
                        "merces-hashes-block", "merces-hashes-copy-row",
                        "merces-hashes-copy-all", "merces-hashes-file"):
        require_clean_teardown(profile.name, report)
    if profile.name.startswith("svd-hashes-") or profile.name in (
            "svd-copyas-block", "svd-keyhelp-file-history", "taviso-hiewkey-file-history",
            "dosprog-kbd-cyr-switch", "dosprog-cursor-enable"):
        require_clean_teardown(profile.name, report)
    if profile.name == "dosprog-cursor-enable":
        oracle = json.loads((ROOT / "docs/evidence/hem/console-hooks.json").read_text())
        native = next(item for item in oracle["run_hem"] if item["module"] == "cursor.HEM")
        hiew = next(item for item in oracle["interactive"] if item["program"] == "HIEW 8.63")
        source = bytes(range(256))
        exchanges = report.get("exchanges") or []
        changed = native["screen_changes"]
        if not (report.get("result") == native["result"] == 0
                and len(exchanges) == 1 and exchanges[0]["service"] == "Menu"
                and exchanges[0]["title"] == " CURSOR "
                and exchanges[0]["text"] == [" Enable ", " Disable", " Mask"]
                and exchanges[0]["answer"] == native["answer"] == "1"
                and exchanges[0]["result"] == 1
                and report.get("hooks") == native["hooks"] == ["WriteConsoleOutputW"]
                and report.get("screen_changes") == changed
                and [item["attribute"] for item in changed] == ["3F", "79", "3F"]
                and any(frame["after"] == "Down" and frame["row"] == 3
                        and any(part["attribute"] == "79" for part in frame["attributes"])
                        for frame in hiew["frames"])
                and (report.get("module") or {}).get("sha256") == oracle["modules"]["cursor.HEM"]["sha256"]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and oracle["input"]["sha256"] == sha256(source)
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: screen, hook, artifact, or source differs from HIEW and helper")
    if profile.name == "dosprog-kbd-cyr-switch":
        oracle = json.loads((ROOT / "docs/evidence/hem/console-hooks.json").read_text())
        native = next(item for item in oracle["run_hem"] if item["module"] == "KBD_CYR.HEM")
        hiew = next(item for item in oracle["typing"] if item["program"] == "HIEW 8.63")
        source = bytes(range(256))
        exchanges = report.get("exchanges") or []
        if not (report.get("result") == native["result"] == 0
                and len(exchanges) == 1 and exchanges[0]["service"] == "Menu"
                and exchanges[0]["title"] == " Use CYR <-> LAT switch "
                and exchanges[0]["text"] == ["    Ctrl + Shift ", "     Alt + Shift ",
                                                "     Disable all "]
                and exchanges[0]["answer"] == native["answer"] == "1"
                and exchanges[0]["result"] == 1
                and report.get("hooks") == native["hooks"] == ["ReadConsoleInputA"]
                and report.get("key_changes") == native["key_changes"]
                and hiew["bytes"] == "A0"
                and hiew["keys"][-4:] == ["F3", "Tab", "f", "F9"]
                and (report.get("module") or {}).get("sha256") == oracle["modules"]["KBD_CYR.HEM"]["sha256"]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and oracle["input"]["sha256"] == sha256(source)
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: hook, key transformation, identity, or source differs from HIEW and helper")
    if profile.name == "hiew-pe-entry-point-here" and not report.get("proposed_edit"):
        raise ValueError(f"{profile.name}: no reviewed edit was proposed")
    if profile.name in {"hiew-xor-block", "dosprog-block-xor"}:
        if (report.get("proposed_edit") or {}).get("changed_bytes") != "16":
            raise ValueError(f"{profile.name}: expected a 16-byte reviewed edit")
    if profile.name == "dosprog-goto-pe-header" and report.get("set_offset") != "80":
        raise ValueError(f"{profile.name}: expected file offset 80, got {report.get('set_offset')!r}")
    if profile.name == "dosprog-block-md5":
        expected = hashlib.md5(bytes(range(0x10, 0x20))).hexdigest().upper()
        shown = json.dumps(report.get("exchanges", [])).upper()
        if expected not in shown:
            raise ValueError(f"{profile.name}: expected digest {expected} was not shown")
    if profile.name == "dosprog-mbytes2-c":
        oracle = json.loads((ROOT / "docs/evidence/hem/mbytes2-live-hiew-863.json").read_text())
        scenario = oracle["scenario"]
        source = bytes(range(256))
        exchanges = report.get("exchanges") or []
        menus = scenario["menus"]
        if not (report.get("result") == 0
                and len(exchanges) == len(menus)
                and all(exchange["service"] == "Menu"
                        and exchange["text"] == menu["items"]
                        and exchange["answer"] == str(menu["selected"])
                        for exchange, menu in zip(exchanges, menus))
                and report.get("clipboard") == scenario["clipboard_text"]
                and sha256(report["clipboard"].encode()) == scenario["clipboard_utf8_sha256"]
                and scenario["input_sha256"] == sha256(source)
                and scenario["input_after_sha256"] == sha256(source)
                and (report.get("module") or {}).get("sha256") == oracle["artifact"]["sha256"]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: menu, clipboard, identity, or source differs from HIEW")
    if profile.name == "dosprog-crack":
        output = work / "orig.bin.CRK"
        text = output.read_text(encoding="latin-1") if output.is_file() else ""
        expected = ["00000010: 4A 10", "00000020: 7A 20", "00000030: 6A 30"]
        if any(line not in text for line in expected):
            raise ValueError(f"{profile.name}: the report does not contain the three expected differences")
    if profile.name == "dosprog-pe-split":
        oracle = json.loads((ROOT / "docs/evidence/hem/windows-hiew-comparison.json").read_text())
        scenario = next(item for item in oracle["scenarios"] if item["name"] == "pe-split")
        if sha256((work / "pe.exe").read_bytes()) != scenario["input_after"]["sha256"]:
            raise ValueError(f"{profile.name}: the input changed")
        for item in scenario["written"]:
            output = work / item["name"]
            if not output.is_file() or output.stat().st_size != item["size"] or sha256(output.read_bytes()) != item["sha256"]:
                raise ValueError(f"{profile.name}: {item['name']} differs from licensed HIEW 8.63")
    if profile.name == "dosprog-pe-win9x":
        status = (report.get("module") or {}).get("portable_status") or {}
        if status.get("status") != "Qualified":
            raise ValueError(f"{profile.name}: exact public artifact was not qualified")
        expected = bytearray(reference.pe_input())
        expected[0xC0] = 1
        expected[0xC8] = 4
        output = work / "pe-win9x-copy.exe"
        if not output.is_file() or output.read_bytes() != expected:
            raise ValueError(f"{profile.name}: the reviewed copy differs from the HIEW byte oracle")
    if profile.name == "taviso-kiewtai-pe":
        if len(report.get("labels") or []) != 93 or len(report.get("colors") or []) != 92:
            raise ValueError(f"{profile.name}: expected 93 labels and 92 colors")
    if profile.name == "hiew-sdk-hem2hem":
        if report.get("hem2hem") != [{"requested": "SAMPLE TWO", "result": 0}]:
            raise ValueError(f"{profile.name}: Sample2 was not called: {report.get('hem2hem')!r}")
    if profile.name == "dosprog-bl-file":
        oracle = json.loads((ROOT / "docs/evidence/hem/windows-hiew-comparison.json").read_text())
        hiew = next(item for item in oracle["scenarios"] if item["name"] == "bl-file")
        native = next(item for item in json.loads(HELPER_RECORD.read_text())["scenarios"]
                      if item["name"] == "bl-file")
        expected = hiew["written"][0]
        output = work / expected["name"]
        if not (hiew["agrees"] and hiew["hiew_status"] == "ok"
                and expected["same_as_helper"] and output.is_file()
                and output.stat().st_size == expected["size"]
                and sha256(output.read_bytes()) == expected["sha256"]
                and report.get("exchanges") == native["report"]["exchanges"]
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == bytes(range(256))):
            raise ValueError(f"{profile.name}: output bytes, prompt, identity, or source differ from HIEW")
    if profile.name == "dosprog-locate":
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/windows-hiew-comparison.json").read_text())["scenarios"]
                    if item["name"] == "locate")
        native = next(item for item in json.loads(HELPER_RECORD.read_text())["scenarios"]
                      if item["name"] == "locate")
        output = work / "Locate.txt"
        contents = output.read_bytes() if output.is_file() else b""
        prefix = b'\r\n\r\n;File: "'
        suffix = b'"\r\n\r\n20 ;;hiewbie probe'
        path = contents[len(prefix):-len(suffix)] if contents.startswith(prefix) and contents.endswith(suffix) else b""
        if not (hiew["agrees"] and hiew["hiew_status"] == "ok"
                and hiew["written"][0]["same_as_helper"]
                and path.replace(b"\\", b"/").split(b"/")[-1] == b"data.bin"
                and b'"' not in path and report.get("exchanges") == native["report"]["exchanges"]
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == bytes(range(256))):
            raise ValueError(f"{profile.name}: saved offset, comment, prompt, identity, or source differ from HIEW")

    if profile.name == "merces-copyas-block":
        paired = json.loads((ROOT / "docs/evidence/hem/windows-hiew-comparison.json").read_text())
        hiew = next(item for item in paired["scenarios"] if item["name"] == "copyas")
        native = next(item for item in json.loads(HELPER_RECORD.read_text())["scenarios"]
                      if item["name"] == "copyas")
        clipboard_oracle = json.loads(
            (ROOT / "docs/evidence/hem/copyas-clipboard-oracle.json").read_text()
        )
        expected = clipboard_oracle["clipboard_text"]
        exchanges = report.get("exchanges") or []
        if not (hiew["agrees"] and hiew["hiew_status"] == "ok"
                and len(exchanges) == 1 and exchanges[0]["service"] == "Menu"
                and exchanges[0]["title"] == "CopyAs" and exchanges[0]["answer"] == "2"
                and exchanges[0]["text"] == native["report"]["exchanges"][0]["text"]
                and report.get("clipboard") == expected
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == bytes(range(256))):
            raise ValueError(f"{profile.name}: menu, clipboard, identity, or source differs from the paired reference")
    if profile.name == "svd-copyas-block":
        oracle = json.loads((ROOT / "docs/evidence/hem/svd-copyas-hiew-863.json").read_text())
        observed = oracle["scenario"]
        source = bytes(range(256))
        expected_clipboard = ", ".join(f"0x{byte:02x}" for byte in source[0x10:0x20])
        exchanges = report.get("exchanges") or []
        lines = exchanges[0].get("text", []) if len(exchanges) == 1 else []
        if not (report.get("result") == 0 and not report.get("error")
                and len(exchanges) == 1 and exchanges[0]["service"] == "Menu"
                and exchanges[0]["title"] == observed["menu_title"]
                and exchanges[0]["answer"] == "4" and exchanges[0]["result"] == 4
                and len(lines) == len(observed["menu_rows_visible_prefix"])
                and all(line.startswith(prefix) for line, prefix in
                        zip(lines, observed["menu_rows_visible_prefix"], strict=True))
                and report.get("clipboard") == observed["clipboard_text"] == expected_clipboard
                and oracle["artifact"]["sha256"] == (report.get("module") or {}).get("sha256")
                and observed["input_sha256"] == observed["input_after_sha256"] == sha256(source)
                and observed["changed_bytes"] == []
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: menu, clipboard, identity, or source differs from HIEW")
    if profile.name in ("svd-keyhelp-file-history", "taviso-hiewkey-file-history"):
        oracle_name = ("svd-keyhelp-hiew-863.json" if profile.name.startswith("svd-")
                       else "taviso-hiewkey-hiew-863.json")
        oracle = json.loads((ROOT / "docs/evidence/hem" / oracle_name).read_text())
        observed = oracle["scenario"]
        source = bytes(range(256))
        exchanges = report.get("exchanges") or []
        lines = exchanges[0].get("text", []) if len(exchanges) == 1 else []
        expected_key = [{"pressed": True, "repeat": 1, "virtual_key": "08",
                         "scan_code": "0E", "character": "007F", "control": "0008"}]
        if not (report.get("result") == 0 and not report.get("error")
                and len(exchanges) == 1 and exchanges[0]["service"] == "Menu"
                and exchanges[0]["title"] == observed["menu_title"]
                and exchanges[0]["answer"] == "2" and exchanges[0]["result"] == 2
                and lines[:3] == observed["menu_rows_visible_prefix"]
                and len(lines) == 6
                and report.get("console_keys") == expected_key
                and oracle["artifact"]["sha256"] == (report.get("module") or {}).get("sha256")
                and (report.get("module") or {}).get("name") == observed["registered_title"]
                and observed["selected_row"] == 2
                and observed["selected_key"] == "Ctrl+Backspace"
                and observed["visible_effect"] == "file history opened after the module returned"
                and observed["input_sha256"] == observed["input_after_sha256"] == sha256(source)
                and observed["changed_bytes"] == []
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: menu, console key, identity, or source differs from HIEW")
    if profile.name.startswith("merces-hashes-"):
        source = reference.pe_input() if profile.name.endswith("file") else bytes(range(256))
        target = work / profile.input_name
        hashed = source if profile.name.endswith("file") else source[0x10:0x20]
        expected = [
            f"{zlib.crc32(hashed):08X}",
            hashlib.md5(hashed).hexdigest(),
            hashlib.sha1(hashed).hexdigest(),
            hashlib.sha256(hashed).hexdigest(),
        ]
        oracle = json.loads((ROOT / "docs/evidence/hem/paired-hiew-863.json").read_text())
        hiew = next(item for item in oracle["scenarios"] if item["name"] == "hashes")
        exchanges = report.get("exchanges") or []
        if not profile.name.endswith("file") and expected != hiew["public_exchange_reference"][0]["text"]:
            raise ValueError(f"{profile.name}: generated input differs from licensed HIEW 8.63")
        copied = {"merces-hashes-copy-row": expected[0],
                  "merces-hashes-copy-all": "\n".join(expected)}.get(profile.name)
        answer = {"merces-hashes-copy-row": "F5", "merces-hashes-copy-all": "F6"}.get(profile.name, "Esc")
        if not (report.get("result") == 0 and not report.get("error")
                and len(exchanges) == (2 if copied else 1)
                and all(item["service"] == "Menu" for item in exchanges)
                and exchanges[0]["title"] == hiew["registered_module"]["name"]
                and exchanges[0]["text"] == expected and exchanges[0]["answer"] == answer
                and (copied is None or (exchanges[1]["text"] == expected
                                        and exchanges[1]["answer"] == ""))
                and report.get("clipboard") == copied
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and target.read_bytes() == source):
            raise ValueError(f"{profile.name}: hash values, menu, identity, or source differ")
    if profile.name.startswith("svd-hashes-"):
        oracle = json.loads((ROOT / "docs/evidence/hem/svd-hashes-hiew-863.json").read_text())
        scenario = next(item for item in oracle["scenarios"] if item["name"] == profile.name)
        source = reference.pe_input() if profile.name.endswith("file") else bytes(range(256))
        hashed = source if profile.name.endswith("file") else source[0x10:0x20]
        values = list(scenario["result_values"].values())
        exchanges = report.get("exchanges") or []
        if not (report.get("result") == 0 and not report.get("error")
                and len(exchanges) == 1 and exchanges[0]["service"] == "Menu"
                and exchanges[0]["title"] == scenario["result_dialog_title"]
                and exchanges[0]["text"] == values and exchanges[0]["answer"] == "Esc"
                and scenario["matches_independent_digest_model"]
                and scenario["result_values"] == svd_hashes_values(hashed)
                and scenario["input_sha256"] == sha256(source)
                and scenario["input_after_sha256"] == sha256(source)
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: hash values, menu, identity, or source differ from HIEW")
    if profile.name == "dosprog-pe-tail":
        oracle = json.loads((ROOT / "docs/evidence/hem/windows-hiew-comparison.json").read_text())
        hiew = next(item for item in oracle["scenarios"] if item["name"] == "pe-tail")
        native = next(item for item in json.loads(HELPER_RECORD.read_text())["scenarios"]
                      if item["name"] == "pe-tail")
        if not (hiew["agrees"] and hiew["hiew_status"] == "ok"
                and hiew["input_after"]["same_as_helper"]
                and report["result"] == native["report"]["result"]
                and report.get("exchanges") == native["report"]["exchanges"]
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and sha256((work / profile.input_name).read_bytes()) == hiew["input_after"]["sha256"]):
            raise ValueError(f"{profile.name}: section-tail report, identity, or source differ from HIEW")
    if profile.name == "dosprog-pe-time":
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/windows-hiew-comparison.json").read_text())["scenarios"]
                    if item["name"] == "pe-time")
        mtime_oracle = json.loads((ROOT / "docs/evidence/hem/pe-time-mtime-hiew-863.json")
                                  .read_text())
        observed = mtime_oracle["scenario"]
        native = next(item for item in json.loads(HELPER_RECORD.read_text())["scenarios"]
                      if item["name"] == "pe-time")
        target = work / profile.input_name
        if not (hiew["agrees"] and hiew["hiew_status"] == "ok"
                and observed["result"] == "ok"
                and mtime_oracle["artifact"]["sha256"] == (report.get("module") or {}).get("sha256")
                and observed["input_sha256"] == sha256(reference.pe_input())
                and observed["input_after_sha256"] == hiew["input_after"]["sha256"]
                and observed["pe_link_time_unix_seconds"] == reference.PE_TIME
                and observed["after_last_write_time_unix_ns"] == reference.PE_TIME * 1_000_000_000
                and report["result"] == native["report"]["result"]
                and report.get("exchanges") == native["report"]["exchanges"]
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and report.get("proposed_edit") is None
                and sha256(target.read_bytes()) == observed["input_after_sha256"]
                and target.stat().st_mtime_ns == observed["after_last_write_time_unix_ns"]):
            raise ValueError(f"{profile.name}: dialog, file time, identity, or source differs from HIEW")
    if profile.name == "dosprog-pe-rwe":
        output = work / "pe-rwe-copy.exe"
        expected = bytearray(reference.pe_input())
        changed = []
        for section in range(4):
            offset = 0x19F + 40 * section
            changed.append({"offset": f"{offset:X}", "before": f"{expected[offset]:02X}",
                            "after": "FF"})
            expected[offset] = 0xFF
        exchanges = report.get("exchanges") or []
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/pe-rwe-hiew-863.json").read_text())["scenarios"]
                    if item["name"] == "pe-rwe")
        if not (hiew["matches"] and hiew["status"] == "ok"
                and all(hiew["dialogs"].values())
                and hiew["input_before"] == sha256(reference.pe_input())
                and hiew["input_after"] == sha256(expected)
                and hiew["changed"] == changed
                and report.get("result") == 0
                and len(exchanges) == 2
                and [item.get("title", "").strip() for item in exchanges]
                == ["PE_RWE.HEM v.1.0 (c).SVD.", "All Ok"]
                and [item.get("answer") for item in exchanges] == ["Enter", "Esc"]
                and [item.get("text") for item in exchanges] == [
                    ["  <Enter> =  set all PE sections for r/w/e  "],
                    [" All PE sections corrected for r/w/e "],
                ]
                and report.get("proposed_edit") == {
                    "summary": "-4 +4 bytes in 4 ranges, 0000019F-00000217",
                    "ranges": 4, "changed_bytes": "4", "copied": True,
                }
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and (work / profile.input_name).read_bytes() == reference.pe_input()
                and output.is_file() and output.read_bytes() == expected):
            raise ValueError(f"{profile.name}: reviewed flags, dialog, identity, or source differ from HIEW")
    if profile.name == "dosprog-pe-tails":
        source = reference.pe_input()
        expected = bytearray(source)
        for section in range(4):
            at = 0x180 + 40 * section
            expected[at:at + 4] = source[at + 8:at + 12]
        changed = [{"offset": f"{at:X}", "before": f"{source[at]:02X}",
                    "after": f"{expected[at]:02X}"}
                   for at in range(len(source)) if source[at] != expected[at]]
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/pe-tails-hiew-863.json").read_text())["scenarios"]
                    if item["name"] == "pe-tails")
        exchanges = report.get("exchanges") or []
        output = work / "pe-tails-copy.exe"
        if not (hiew["matches"] and hiew["status"] == "ok"
                and all(hiew["dialogs"].values())
                and hiew["input_before"] == sha256(source)
                and hiew["input_after"] == sha256(expected)
                and hiew["changed"] == changed
                and report.get("result") == 0
                and len(exchanges) == 2
                and [item.get("title", "").strip() for item in exchanges]
                == ["PE_TAILS.HEM v.1.0 (c).SVD.", "All Ok"]
                and [item.get("answer") for item in exchanges] == ["Enter", "Esc"]
                and [item.get("text") for item in exchanges] == [
                    ["  <Enter> =  set all PE sections for no tails  "],
                    [" All PE sections corrected for no tails "],
                ]
                and report.get("proposed_edit") == {
                    "summary": "-7 +7 bytes in 4 ranges, 00000181-000001F9",
                    "ranges": 4, "changed_bytes": "7", "copied": True,
                }
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and (work / profile.input_name).read_bytes() == source
                and output.is_file() and output.read_bytes() == expected):
            raise ValueError(f"{profile.name}: reviewed sizes, dialog, identity, or source differ from HIEW")
    if profile.name == "dosprog-pe-hints":
        source = reference.pe_input()
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/pe-hints-hiew-863.json").read_text())["scenarios"]
                    if item["name"] == "pe-hints")
        native = bytearray(source)
        portable = bytearray(source)
        places = {"ExitProcess": 0x860, "GetModuleHandleA": 0x86E}
        # HIEW reads the host's real kernel32 export indices. The portable
        # interpreter reports indices from its own emulated export table.
        portable_hints = {"ExitProcess": 28, "GetModuleHandleA": 87}
        for name, at in places.items():
            native[at:at + 2] = int(hiew["import_hints"][name]).to_bytes(2, "little")
            portable[at:at + 2] = portable_hints[name].to_bytes(2, "little")
        exchanges = report.get("exchanges") or []
        output = work / "pe-hints-copy.exe"
        if not (hiew["matches"] and hiew["status"] == "ok"
                and all(hiew["dialogs"].values())
                and hiew["input_before"] == sha256(source)
                and hiew["input_after"] == sha256(native)
                and hiew["import_hints"] == {"ExitProcess": 354, "GetModuleHandleA": 633}
                and report.get("result") == 0
                and len(exchanges) == 2
                and [item.get("title", "").strip() for item in exchanges]
                == ["PE_HINTS.HEM v.1.0 (c).SVD.", "All Ok"]
                and [item.get("answer") for item in exchanges] == ["Enter", "Esc"]
                and [item.get("text") for item in exchanges] == [
                    ["  <Enter> = Correct all import hints "],
                    [" Import hints corrected "],
                ]
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and (work / profile.input_name).read_bytes() == source
                and output.is_file() and output.read_bytes() == portable):
            raise ValueError(f"{profile.name}: export indices, dialog, identity, or source differ from the paired reference")
    if profile.name == "dosprog-pe-aslr":
        source = reference.pe_input()
        at = int.from_bytes(source[0x3C:0x40], "little") + 22
        expected = bytearray(source)
        flags = int.from_bytes(expected[at:at + 2], "little") | 1
        expected[at:at + 2] = flags.to_bytes(2, "little")
        changed = [{"offset": f"{offset:X}", "before": f"{source[offset]:02X}",
                    "after": f"{expected[offset]:02X}"}
                   for offset in range(len(source)) if source[offset] != expected[offset]]
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/pe-aslr-hiew-863.json").read_text())["scenarios"]
                    if item["name"] == "pe-aslr")
        exchanges = report.get("exchanges") or []
        output = work / "pe-aslr-copy.exe"
        if not (hiew["matches"] and hiew["status"] == "ok"
                and all(hiew["dialogs"].values())
                and hiew["input_before"] == sha256(source)
                and hiew["input_after"] == sha256(expected)
                and hiew["changed"] == changed
                and report.get("result") == 0
                and len(exchanges) == 2
                and [item.get("title", "").strip() for item in exchanges]
                == ["PE_ASLR.HEM v.1.0 (c).SVD.", "All Ok"]
                and [item.get("answer") for item in exchanges] == ["Enter", "Esc"]
                and [item.get("text") for item in exchanges] == [
                    [' <Enter> = set "Relocations Stripped" flag (no ASLR) '],
                    [' PE-file "Relocations Stripped" flag is set.'],
                ]
                and report.get("proposed_edit") == {
                    "summary": "-1 +1 bytes in 1 range, 00000096-00000096",
                    "ranges": 1, "changed_bytes": "1", "copied": True,
                }
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and (work / profile.input_name).read_bytes() == source
                and output.is_file() and output.read_bytes() == expected):
            raise ValueError(f"{profile.name}: reviewed flag, dialogs, identity, or source differ from HIEW")
    if profile.name.startswith("dosprog-pe-ovl-"):
        source = hiew_reference.INPUTS["pe-ovl.exe"]
        scenario_name = profile.name.removeprefix("dosprog-")
        hiew = next(item for item in json.loads(
            (ROOT / "docs/evidence/hem/pe-ovl-hiew-863.json").read_text())["scenarios"]
                    if item["name"] == scenario_name)
        choices = ["Strip", "Add", "Save", "Goto"]
        selected = {"pe-ovl-goto": ("4", 4), "pe-ovl-save": ("3", 3),
                    "pe-ovl-strip": ("1", 1)}[scenario_name]
        exchanges = report.get("exchanges") or []
        menu = {"service": "Menu", "title": "Overlay: 0x40 bytes", "text": choices,
                "answer": selected[0], "result": selected[1]}
        if not (hiew["matches"] and hiew["status"] == "ok"
                and hiew["input_before"] == sha256(source)
                and report["result"] == 0
                and exchanges[0:1] == [menu]
                and report.get("portable_resources") == RESOURCE_PROFILES[profile.resource_profile]
                and (report.get("module") or {}).get("portable_status", {}).get("status") == "Qualified"
                and (work / profile.input_name).read_bytes() == source):
            raise ValueError(f"{profile.name}: menu, identity, or source differs from HIEW")
        if scenario_name == "pe-ovl-goto":
            if not (len(exchanges) == 1 and report.get("set_offset") == hiew["offset"]["expected"]
                    and hiew["input_after"] == sha256(source)
                    and report.get("proposed_edit") is None):
                raise ValueError(f"{profile.name}: overlay offset differs from HIEW")
        elif scenario_name == "pe-ovl-save":
            output = work / "overlay.bin"
            if not (len(exchanges) == 2
                    and exchanges[1] == {"service": "GetString", "title": "Save Overlay to file:",
                                         "text": ["overlay.bin"], "answer": "Enter", "result": 1}
                    and output.is_file() and output.read_bytes() == hiew_reference.OVERLAY
                    and hiew["saved_size"] == len(hiew_reference.OVERLAY)
                    and hiew["saved_sha256"] == sha256(hiew_reference.OVERLAY)
                    and hiew["input_after"] == sha256(source)
                    and report.get("proposed_edit") is None):
                raise ValueError(f"{profile.name}: saved overlay differs from HIEW")
        else:
            output = work / "pe-ovl-copy.exe"
            if not (len(exchanges) == 1
                    and report.get("proposed_edit") == {
                        "summary": "-64 +0 bytes in 1 range, 00000E00-00000E3F",
                        "ranges": 1, "changed_bytes": "64", "copied": True,
                    }
                    and output.is_file() and output.read_bytes() == reference.pe_input()
                    and hiew["input_after"] == sha256(reference.pe_input())
                    and hiew["size_after"] == len(reference.pe_input())):
                raise ValueError(f"{profile.name}: reviewed strip differs from HIEW")


def run_profile(profile: Profile, hiewbie: Path, host: Path, work: Path) -> tuple[list[str], dict]:
    for name, path in profile.modules:
        if not path.is_file():
            raise SystemExit(f"{profile.name}: prepared module is missing: {path}")
        shutil.copyfile(path, work / name)
    inputs = {
        **catalog.INPUTS,
        "pe.exe": reference.pe_input(),
        "pe-ovl.exe": hiew_reference.INPUTS["pe-ovl.exe"],
        "kiewtai.exe": kiewtai_pe(),
    }
    (work / "orig.bin").write_bytes(reference.original_for_crack())
    target = work / profile.input_name
    target.write_bytes(inputs[profile.input_name])
    negative_traces: list[str] = []
    if profile.name in ("dosprog-pe-rwe", "dosprog-pe-tails", "dosprog-pe-hints", "dosprog-pe-aslr"):
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        for case, options in (
            ("cancel", ("--mode", "code", "--hem-answer", "Esc")),
            ("read-only", ("--mode", "code", "--read-only", "--hem-answer", "Enter")),
        ):
            if profile.name == "dosprog-pe-aslr" and case == "read-only":
                # This module asks for input only after opening the file for
                # writing; the read-only denial therefore consumes no answer.
                options = ("--mode", "code", "--read-only")
            trace_path = work / f"{profile.name}-{case}.trace"
            environment["HIEWBIE_HEM_QUALIFICATION_TRACE"] = str(trace_path)
            rejected = subprocess.run(
                [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
                 *options, str(target)],
                cwd=work, env=environment, capture_output=True, timeout=300,
            )
            rejection = json.loads(rejected.stdout)
            require_clean_teardown(profile.name, rejection)
            if (rejected.returncode != 0 or rejection.get("result") != -1
                    or not rejection.get("error") or rejection.get("proposed_edit")
                    or (work / f"{profile.name.removeprefix('dosprog-')}-copy.exe").exists()
                    or target.read_bytes() != inputs[profile.input_name]):
                raise ValueError(f"{profile.name}: {case} changed bytes or published a copy")
            negative_traces.extend(trace_check.trace_lines(trace_path))
    if profile.name == "dosprog-pe-time":
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        seeded_time = 1_700_000_000_000_000_000
        for case, options in (
            ("cancel", ("--mode", "code", "--hem-answer", "Esc")),
            ("read-only", ("--mode", "code", "--read-only", "--hem-answer", "1",
                           "--hem-answer", "Enter", "--hem-answer", "Esc")),
        ):
            os.utime(target, ns=(seeded_time, seeded_time))
            trace_path = work / f"{profile.name}-{case}.trace"
            environment["HIEWBIE_HEM_QUALIFICATION_TRACE"] = str(trace_path)
            rejected = subprocess.run(
                [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
                 *options, str(target)],
                cwd=work, env=environment, capture_output=True, timeout=300,
            )
            rejection = json.loads(rejected.stdout)
            if (not rejection.get("error") or rejection.get("proposed_edit")
                    or target.read_bytes() != inputs[profile.input_name]
                    or target.stat().st_mtime_ns != seeded_time):
                raise ValueError(f"{profile.name}: {case} changed bytes or metadata")
            negative_traces.extend(trace_check.trace_lines(trace_path))
    if profile.name in ("dosprog-bl-file", "merces-copyas-block", "svd-copyas-block"):
        # A declined prompt must leave the source and output state alone.
        # The successful replay below starts a clean child afterward.
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        canceled = subprocess.run(
            [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
             "--mode", "hex", "--extension-block",
             "0:40" if profile.name == "dosprog-bl-file" else "10:20",
             "--hem-answer", "Esc",
             str(target)],
            cwd=work, env=environment, capture_output=True, timeout=300,
        )
        canceled_report = json.loads(canceled.stdout)
        if profile.name == "dosprog-bl-file":
            if (canceled.returncode != 0 or canceled_report.get("result") != -1
                    or not canceled_report.get("error") or (work / "00000000").exists()
                    or target.read_bytes() != inputs[profile.input_name]):
                raise ValueError(f"{profile.name}: cancel wrote an output or changed the source")
        else:
            if (canceled.returncode != 0 or canceled_report.get("result") != 0
                    or canceled_report.get("clipboard") or canceled_report.get("proposed_edit")
                    or target.read_bytes() != inputs[profile.input_name]):
                raise ValueError(f"{profile.name}: cancel changed the clipboard or source")
    if profile.name == "dosprog-locate":
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        canceled = subprocess.run(
            [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
             "--mode", "hex", "--offset", "20", "--hem-answer", "Esc", str(target)],
            cwd=work, env=environment, capture_output=True, timeout=300,
        )
        canceled_report = json.loads(canceled.stdout)
        if (canceled.returncode != 0 or canceled_report.get("result") != 0
                or canceled_report.get("error") or (work / "Locate.txt").exists()
                or target.read_bytes() != inputs[profile.input_name]):
            raise ValueError(f"{profile.name}: cancel wrote an output or changed the source")
    if profile.name == "dosprog-pe-split":
        # A canceled invocation must not publish any of the six outputs. The
        # successful replay below then exercises a clean successor process.
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        canceled = subprocess.run(
            [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
             "--mode", "code", "--hem-answer", "Esc", str(target)],
            cwd=work, env=environment, capture_output=True, timeout=300,
        )
        canceled_report = json.loads(canceled.stdout)
        outputs = ("dosstub.bin", "pe.exe.pe", "section0.bin", "section1.bin",
                   "section2.bin", "section3.bin")
        if (canceled.returncode != 0 or canceled_report.get("result", 0) >= 0
                or not canceled_report.get("error")
                or target.read_bytes() != inputs[profile.input_name]
                or any((work / name).exists() for name in outputs)):
            raise ValueError(f"{profile.name}: cancel changed the source or published an output")
    if profile.name == "dosprog-pe-win9x":
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        for case, options in (
            ("decline", ("--mode", "code", "--hem-answer", "Esc")),
            ("read-only", ("--mode", "code", "--read-only", "--hem-answer", "Enter")),
        ):
            trace_path = work / f"{profile.name}-{case}.trace"
            environment["HIEWBIE_HEM_QUALIFICATION_TRACE"] = str(trace_path)
            rejected = subprocess.run(
                [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
                 *options, str(target)],
                cwd=work, env=environment, capture_output=True, timeout=300,
            )
            rejection = json.loads(rejected.stdout)
            if (rejected.returncode != 0 or rejection.get("result") != -1
                    or not rejection.get("error")
                    or rejection.get("proposed_edit") or target.read_bytes() != inputs[profile.input_name]):
                raise ValueError(f"{profile.name}: {case} did not fail closed")
            negative_traces.extend(trace_check.trace_lines(trace_path))
    if profile.name == "dosprog-pe-ovl-strip":
        environment = os.environ.copy()
        environment["HIEWBIE_HEM_HOST"] = str(host)
        for case, options in (
            ("cancel", ("--mode", "hex", "--hem-answer", "Esc")),
            ("read-only", ("--mode", "hex", "--read-only", "--hem-answer", "1")),
        ):
            trace_path = work / f"{profile.name}-{case}.trace"
            environment["HIEWBIE_HEM_QUALIFICATION_TRACE"] = str(trace_path)
            rejected = subprocess.run(
                [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json",
                 *options, str(target)],
                cwd=work, env=environment, capture_output=True, timeout=300,
            )
            rejection = json.loads(rejected.stdout)
            if (rejected.returncode != 0 or rejection.get("result") != -1
                    or not rejection.get("error") or rejection.get("proposed_edit")
                    or rejection.get("file_changed") or (work / "pe-ovl-copy.exe").exists()
                    or (work / "overlay.bin").exists()
                    or target.read_bytes() != inputs[profile.input_name]):
                raise ValueError(f"{profile.name}: {case} changed bytes or published output")
            if trace_path.is_file():
                negative_traces.extend(trace_check.trace_lines(trace_path))
    trace = work / f"{profile.name}.trace"
    command = [str(hiewbie), "--run-hem", str(work / profile.modules[0][0]), "--json"]
    for peer, _ in profile.modules[1:]:
        command += ["--hem-peer", str(work / peer)]
    command += [*profile.arguments, str(target)]
    if profile.name in catalog.CASES and catalog.CASES[profile.name].copy:
        command[-1:-1] = ["--extension-copy", str(work / "catalog-copy.bin")]
    if profile.name == "dosprog-pe-win9x":
        command.insert(-1, "--extension-copy")
        command.insert(-1, str(work / "pe-win9x-copy.exe"))
    if profile.name == "dosprog-pe-rwe":
        command.insert(-1, "--extension-copy")
        command.insert(-1, str(work / "pe-rwe-copy.exe"))
    if profile.name == "dosprog-pe-tails":
        command.insert(-1, "--extension-copy")
        command.insert(-1, str(work / "pe-tails-copy.exe"))
    if profile.name == "dosprog-pe-hints":
        command.insert(-1, "--extension-copy")
        command.insert(-1, str(work / "pe-hints-copy.exe"))
    if profile.name == "dosprog-pe-aslr":
        command.insert(-1, "--extension-copy")
        command.insert(-1, str(work / "pe-aslr-copy.exe"))
    if profile.name == "dosprog-pe-ovl-strip":
        command.insert(-1, "--extension-copy")
        command.insert(-1, str(work / "pe-ovl-copy.exe"))
    environment = os.environ.copy()
    environment["HIEWBIE_HEM_HOST"] = str(host)
    environment["HIEWBIE_HEM_QUALIFICATION_TRACE"] = str(trace)
    done = subprocess.run(command, cwd=work, env=environment, capture_output=True, timeout=300)
    if done.returncode != 0:
        raise ValueError(
            f"{profile.name}: hiewbie exited {done.returncode}: {done.stderr.decode('utf-8', 'replace')}"
        )
    report = json.loads(done.stdout)
    validate(profile, report, work)
    return sorted(set(negative_traces + trace_check.trace_lines(trace))), report


def replay(arguments: argparse.Namespace) -> None:
    chosen = profiles(arguments.cache)
    record = json.loads(RECORD.read_text(encoding="utf-8")) if RECORD.is_file() else {}
    revision = trace_check.engine_revision()
    generated: dict[str, dict] = {}
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="hem-qualification-") as temporary:
        root = Path(temporary)
        for profile in chosen:
            folder = root / profile.name
            folder.mkdir()
            actual, _ = run_profile(profile, arguments.hiewbie.resolve(), arguments.host.resolve(), folder)
            artifacts = [
                {"name": name, "sha256": sha256(path.read_bytes())}
                for name, path in profile.modules
            ]
            generated[profile.name] = {
                "artifacts": artifacts,
                "scenario": profile.description,
                "resource_profile": profile.resource_profile,
                "trace": actual,
            }
            if not arguments.write_record:
                problems = trace_check.compare(record, profile.name, actual, revision)
                pinned = record.get("profiles", {}).get(profile.name, {})
                if pinned.get("artifacts") != artifacts:
                    problems.append("module names or SHA-256 values differ from the qualified artifacts")
                if problems:
                    failures.append(
                        f"portable HEM qualification drift for {profile.name}:\n" + "\n".join(problems)
                    )
            print(f"replayed portable HEM qualification: {profile.name}")
    if failures:
        raise SystemExit("\n\n".join(failures))
    if arguments.write_record:
        document = {
            "schema_version": 1,
            "purpose": "Deterministic reached-operation baselines for portable HEM qualification",
            "engine": {
                "repository": "https://github.com/stokaro/retrowin32",
                "revision": revision,
            },
            "resource_profiles": RESOURCE_PROFILES,
            "profiles": generated,
        }
        RECORD.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
        print(f"wrote {RECORD.relative_to(ROOT)}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    preparing = commands.add_parser("prepare")
    preparing.add_argument("--cache", type=Path, required=True)
    preparing.add_argument("--arcforge", type=Path)
    running = commands.add_parser("replay")
    running.add_argument("--cache", type=Path, required=True)
    running.add_argument("--hiewbie", type=Path, required=True)
    running.add_argument("--host", type=Path, required=True)
    running.add_argument("--write-record", action="store_true")
    arguments = parser.parse_args()
    if arguments.command == "prepare":
        prepare(arguments.cache, arguments.arcforge)
    else:
        replay(arguments)


if __name__ == "__main__":
    main()
