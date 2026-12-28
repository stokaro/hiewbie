#!/usr/bin/env python3
"""Run the prepared HEM corpus (#585) on a backend and report what works (#586).

Each supported variant has scenarios: hiewbie runs the module with
`--run-hem --json` on a generated input, with answers for its questions, and
the scenario's check compares what the module did with values computed here
from the inputs. A variant passes when every check of every scenario passes.
SECTOR is excluded from support and is listed as excluded.

    hem_corpus_run.py kit --target TARGET_DIR --output KIT [--cache DIR]
        A folder for a Windows x64 host: run run.cmd there; it writes out\\.
    hem_corpus_run.py windows --context DOCKER_CONTEXT --target TARGET_DIR [--cache DIR] [--commit SHA]
        Builds the kit, runs it in a Windows Server Core container with
        Hyper-V isolation and no network, and reduces the outputs.
    hem_corpus_run.py local --hiewbie PATH --backend ID [--cache DIR] [--commit SHA]
        Runs the scenarios with the hiewbie of this host and reduces them.
    hem_corpus_run.py reduce --outputs OUT --backend ID [--commit SHA]
        Turns the outputs of a run into docs/evidence/hem/corpus-results/ID.json.
    hem_corpus_run.py report
        Writes docs/hem-corpus-results.md from the results of every backend.

The corpus must be prepared first (hem_corpus.py fetch and prepare); a missing
or changed file is a preparation error. The modules are third-party native
code: run them only in a disposable environment.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_corpus as corpus  # noqa: E402
import hem_catalog_cases as catalog  # noqa: E402
import hem_windows_reference as reference  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]


def display_path(path: Path) -> str:
    """A path relative to the repository when it is inside it."""
    return str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path)
RESULTS = ROOT / "docs/evidence/hem/corpus-results"
REPORT = ROOT / "docs/hem-corpus-results.md"
WINDOWS_HELPER_REFERENCE = ROOT / "docs/evidence/hem/windows-helper-reference.json"

STAGES = (
    "archive received and verified",
    "recognized as a 32-bit HEM DLL",
    "loaded by the backend",
    "HEM initialization finished",
    "offered where the interface offers it",
    "an operation ran",
    "its result was verified",
)
STATUSES = ("passed", "failed", "blocked", "not_run")
# The order in which a stage's statuses combine: the first one present wins.
WORST = ("failed", "blocked", "not_run", "passed")

# Backends the report lists even without results, and why they have none.
BACKENDS = {
    "windows-x64-hyperv": {
        "title": "Windows x64, native helper",
        "description": "hiewbie.exe with the 32-bit helper, Windows Server Core 2022 in a Hyper-V container "
                       "without network and without a desktop",
    },
    "macos-arm64": {
        "title": "macOS arm64",
        "description": "hiewbie for macOS on Apple silicon with the restricted portable emulated HEM runtime",
    },
    "macos-x86_64": {
        "title": "macOS x86-64",
        "description": "hiewbie for macOS x86-64 with the restricted portable emulated HEM runtime",
        "missing": ("not_run", "the package carries the helper, but this evidence update has no x86-64 run (#609)"),
    },
    "linux-x86_64": {
        "title": "Linux x86-64",
        "description": "hiewbie for Linux x86-64 with the restricted portable emulated HEM runtime",
        "missing": ("not_run", "no Linux x86-64 corpus run is recorded"),
        "focused": "[The focused frontend replay](evidence/hem/frontend-qualification-517.md) "
                   "verified XorBlock and PeEntryPointHere through F11 in the Linux x86-64 release package.",
    },
    "linux-arm64": {
        "title": "Linux arm64",
        "description": "hiewbie for Linux arm64 with the restricted portable emulated HEM runtime",
        "missing": ("not_run", "the package carries the helper, but this evidence update has no Linux arm64 per-module run (#609)"),
    },
    "linux-riscv64": {
        "title": "Linux RISC-V 64",
        "description": "hiewbie for Linux RISC-V 64 with the restricted portable emulated HEM runtime",
        "missing": ("not_run", "the package carries the helper, but this evidence update has no Linux RISC-V 64 per-module run (#609)"),
    },
    "freebsd-x86_64": {
        "title": "FreeBSD x86-64",
        "description": "hiewbie for FreeBSD x86-64 with the restricted portable emulated HEM runtime",
        "missing": ("not_run", "no FreeBSD x86-64 corpus run is recorded"),
        "focused": "[The focused frontend replay](evidence/hem/frontend-qualification-517.md) "
                   "verified XorBlock and PeEntryPointHere through F11 in a FreeBSD 14.5 amd64 guest.",
    },
    "freebsd-arm64": {
        "title": "FreeBSD arm64",
        "description": "hiewbie for FreeBSD arm64 with the restricted portable emulated HEM runtime",
        "missing": ("not_run", "the package carries the helper, but this evidence update has no FreeBSD arm64 per-module run (#609)"),
    },
    "browser": {
        "title": "Packaged browser",
        "description": "the packaged browser editor with a dedicated restricted portable HEM worker",
        "missing": ("not_run", "no browser corpus run is recorded"),
        "focused": "[The focused frontend replay](evidence/hem/frontend-qualification-517.md) "
                   "verified XorBlock and PeEntryPointHere in the opt-in Chromium package. "
                   "The standard package does not include the HEM worker.",
    },
    "windows-arm64": {
        "title": "Windows arm64, native helper",
        "description": "hiewbie.exe for Arm64 with the x86 helper under Windows emulation",
        "missing": ("not_run", "no Windows ARM64 corpus run is recorded"),
        "focused": "[The focused Windows ARM64 replay](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay) "
                   "verified XorBlock and PeEntryPointHere with the packaged x86 helper.",
    },
}

DATA = catalog.DATA
OVERLAY = b"hiewbie overlay!" * 4
PE = reference.pe_input()
CRACK_ORIGINAL = reference.original_for_crack()
INPUTS = {
    **catalog.INPUTS,
    "pe.exe": PE,
    "pe-ovl.exe": PE + OVERLAY,
    "orig.bin": CRACK_ORIGINAL,
}
INPUT_NOTES = {
    **catalog.INPUT_NOTES,
    "data.bin": "bytes 00..FF",
    "pe.exe": "the generated PE32 program of the HEM reference kit",
    "pe-ovl.exe": "pe.exe followed by a 64-byte overlay",
    "orig.bin": "data.bin with bytes 10, 20 and 30 XORed with 5A, for CRACK",
}


def answers(*values: str) -> list[str]:
    out: list[str] = []
    for value in values:
        out += ["--hem-answer", value]
    return out


@dataclass
class Outcome:
    """What a scenario produced, as the reduce step reads it back."""

    report: dict | None
    stderr: str
    meta: dict
    copy: bytes | None
    files: dict[str, bytes]
    environment: dict

    def exchange(self, index: int) -> dict:
        exchanges = (self.report or {}).get("exchanges") or []
        return exchanges[index] if index < len(exchanges) else {}

    def texts(self, index: int) -> list[str]:
        return [line.strip() for line in self.exchange(index).get("text") or []]

    def written(self, name: str) -> bytes | None:
        """A file the module left, by its name, wherever it left it."""
        found = [data for path, data in self.files.items() if path.split("/")[-1].lower() == name.lower()]
        return found[0] if len(found) == 1 else None


# A check returns (name, passed, detail); passed is None when the backend
# cannot observe the result.
Check = tuple[str, "bool | None", str]


@dataclass
class Scenario:
    name: str
    variant: str
    arguments: list[str]
    input: str
    check: Callable[[Outcome], list[Check]]
    peers: list[str] = field(default_factory=list)
    extras: list[str] = field(default_factory=list)
    copy: bool = False
    post: list[str] = field(default_factory=list)


# PE fields of the generated input.
E_LFANEW = struct.unpack_from("<I", PE, 0x3C)[0]
PE_SECTIONS = struct.unpack_from("<H", PE, E_LFANEW + 6)[0]
PE_OPTIONAL = E_LFANEW + 24
PE_TABLE = PE_OPTIONAL + struct.unpack_from("<H", PE, E_LFANEW + 20)[0]

# Name-table indices in the exact retrowin32 builtin KERNEL32.dll pinned by
# hiewbie-hem-portable.  They are the independent oracle for PE-Hints on the
# emulated backend, just as the Windows runner derives its values from the
# SysWOW64 DLL used by the native helper.
PORTABLE_IMPORT_HINTS = {"ExitProcess": 28, "GetModuleHandleA": 87}


def sections(image: bytes) -> list[tuple[str, int, int, int, int, int]]:
    """Name, virtual size, RVA, raw size, raw offset and flags of each section."""
    out = []
    for index in range(PE_SECTIONS):
        name, virtual, rva, size, offset = struct.unpack_from("<8sIIII", image, PE_TABLE + 40 * index)
        flags = struct.unpack_from("<I", image, PE_TABLE + 40 * index + 36)[0]
        out.append((name.rstrip(b"\0").decode("ascii", "replace"), virtual, rva, size, offset, flags))
    return out


def changed_offsets(before: bytes, after: bytes) -> set[int]:
    return {index for index in range(min(len(before), len(after))) if before[index] != after[index]}


def field_offsets(start: int, size: int) -> set[int]:
    return set(range(start, start + size))


def parses(image: bytes) -> bool:
    """The edited file is still a PE32 file whose sections lie in it."""
    try:
        if image[:2] != b"MZ" or image[E_LFANEW:E_LFANEW + 4] != b"PE\0\0":
            return False
        return all(offset + size <= len(image) for _, _, _, size, offset, _ in sections(image))
    except struct.error:
        return False


def result_ok(outcome: Outcome) -> Check:
    report = outcome.report or {}
    return ("module returned without an error", report.get("result") is not None and report["result"] >= 0
            and not report.get("error"), f"result {report.get('result')}, error {report.get('error')!r}")


def check_copy(outcome: Outcome, allowed: set[int], expect: Callable[[bytes], tuple[bool, str]]) -> list[Check]:
    copy = outcome.copy
    if copy is None:
        return [result_ok(outcome), ("the edited copy was written", False, "no copy")]
    changed = changed_offsets(PE, copy)
    outside = sorted(changed - allowed)
    passed, detail = expect(copy)
    return [
        result_ok(outcome),
        ("only the expected fields changed", len(copy) == len(PE) and not outside,
         f"{len(changed)} bytes changed" + (f", outside the fields: {[f'{offset:X}' for offset in outside]}"
                                            if outside else "")),
        ("the fields hold the expected values", passed, detail),
        ("the file still parses", parses(copy), ""),
    ]


def check_crack(outcome: Outcome) -> list[Check]:
    text = (outcome.written("orig.bin.CRK") or b"").decode("latin-1")
    expected = [f"{offset:08X}: {CRACK_ORIGINAL[offset]:02X} {DATA[offset]:02X}"
                for offset in range(len(DATA)) if CRACK_ORIGINAL[offset] != DATA[offset]]
    missing = [line for line in expected if line not in text]
    return [result_ok(outcome), ("the report lists each changed byte", bool(text) and not missing,
                                 f"missing {missing}" if missing else f"{len(expected)} lines")]


def check_offset(expected: int) -> Callable[[Outcome], list[Check]]:
    def check(outcome: Outcome) -> list[Check]:
        shown = (outcome.report or {}).get("set_offset")
        return [result_ok(outcome), ("the editor is sent to the expected offset", shown == f"{expected:X}",
                                     f"set_offset {shown}, expected {expected:X}")]
    return check


def check_rwe(outcome: Outcome) -> list[Check]:
    allowed = set().union(*(field_offsets(PE_TABLE + 40 * index + 36, 4) for index in range(PE_SECTIONS)))

    def expect(copy: bytes) -> tuple[bool, str]:
        flags = [entry[5] for entry in sections(copy)]
        wanted = 0xE000_0000
        return (all(value & wanted == wanted for value in flags) and
                all(value & 0x00FF_FFFF == before[5] & 0x00FF_FFFF for value, before in zip(flags, sections(PE))),
                "flags " + " ".join(f"{value:08X}" for value in flags))
    return check_copy(outcome, allowed, expect)


def check_tails(outcome: Outcome) -> list[Check]:
    allowed = set().union(*(field_offsets(PE_TABLE + 40 * index + 8, 4) for index in range(PE_SECTIONS)))

    def expect(copy: bytes) -> tuple[bool, str]:
        after = sections(copy)
        return (all(entry[1] == max(before[1], before[3]) for entry, before in zip(after, sections(PE))),
                "virtual sizes " + " ".join(f"{entry[1]:X}" for entry in after))
    return check_copy(outcome, allowed, expect)


def check_aslr(outcome: Outcome) -> list[Check]:
    at = E_LFANEW + 22

    def expect(copy: bytes) -> tuple[bool, str]:
        value = struct.unpack_from("<H", copy, at)[0]
        return value == struct.unpack_from("<H", PE, at)[0] | 1, f"characteristics {value:04X}"
    return check_copy(outcome, field_offsets(at, 2), expect)


def check_win9x(outcome: Outcome) -> list[Check]:
    os_major, subsystem_major = PE_OPTIONAL + 40, PE_OPTIONAL + 48
    shown = " ".join(outcome.texts(1))
    match = re.search(r"set to (\d+)/(\d+)", shown)

    def expect(copy: bytes) -> tuple[bool, str]:
        os_version = struct.unpack_from("<HH", copy, os_major)
        subsystem = struct.unpack_from("<HH", copy, subsystem_major)
        reported = (int(match.group(1)), int(match.group(2))) if match else None
        return (subsystem == (4, 0) and reported == (os_version[0], subsystem[0]),
                f"OS {os_version[0]}.{os_version[1]}, subsystem {subsystem[0]}.{subsystem[1]}, message {reported}")
    return check_copy(outcome, field_offsets(os_major, 4) | field_offsets(subsystem_major, 4), expect)


def check_hints(outcome: Outcome) -> list[Check]:
    expected = outcome.environment.get("import_hints") or {}
    rdata = next(entry for entry in sections(PE) if entry[0] == ".rdata")
    lookup = rdata[4] + 0x40

    def hint_offsets() -> dict[str, int]:
        out = {}
        for index, name in enumerate(reference.PE_IMPORTS):
            rva = struct.unpack_from("<I", PE, lookup + 4 * index)[0]
            out[name.decode()] = rva - rdata[2] + rdata[4]
        return out

    places = hint_offsets()
    allowed = set().union(*(field_offsets(offset, 2) for offset in places.values()))

    def expect(copy: bytes) -> tuple[bool, str]:
        hints = {name: struct.unpack_from("<H", copy, offset)[0] for name, offset in places.items()}
        if not expected:
            return False, f"hints {hints}; the backend gave no export indices to compare with"
        return hints == expected, f"hints {hints}, export indices of KERNEL32.dll {expected}"
    return check_copy(outcome, allowed, expect)


def check_tail(outcome: Outcome) -> list[Check]:
    tail = int(reference.pe_tail(PE), 16)
    shown = " ".join(outcome.texts(0))
    return [result_ok(outcome), ("the tail is reported at its offset", f"MZ+{tail:X}" in shown and ".text" in shown,
                                 shown)]


def check_overlay_save(outcome: Outcome) -> list[Check]:
    saved = outcome.written("overlay.bin")
    return [result_ok(outcome), ("the saved file holds the overlay", saved == OVERLAY,
                                 f"{len(saved)} bytes" if saved is not None else "no overlay.bin")]


def check_overlay_strip(outcome: Outcome) -> list[Check]:
    after = outcome.meta.get("input_after") or {}
    expected = hashlib.sha256(PE).hexdigest()
    report = outcome.report or {}
    if outcome.copy is not None:
        return [result_ok(outcome),
                ("the reviewed copy lost only its overlay", outcome.copy == PE,
                 f"{len(outcome.copy)} bytes"),
                ("the open input stayed unchanged", after.get("sha256") == hashlib.sha256(PE + OVERLAY).hexdigest(),
                 f"{after.get('size')} bytes after"),
                ("the change was proposed for review", bool((report.get("proposed_edit") or {}).get("copied"))
                 and not report.get("file_changed"), repr(report.get("proposed_edit")))]
    return [result_ok(outcome),
            ("the file lost its overlay and nothing else", after.get("sha256") == expected,
             f"{after.get('size')} bytes after"),
            ("hiewbie reports that the module changed the file", bool(report.get("file_changed")),
             "")]


def check_block_xor(outcome: Outcome) -> list[Check]:
    expected = DATA[:0x10] + bytes(byte ^ 0x5A for byte in DATA[0x10:0x20]) + DATA[0x20:]
    return [result_ok(outcome), ("the block is XORed with 5A", outcome.copy == expected,
                                 "no copy" if outcome.copy is None else "")]


def check_md5(outcome: Outcome) -> list[Check]:
    expected = hashlib.md5(DATA[0x10:0x20]).hexdigest().upper()
    shown = " ".join(outcome.texts(0)).upper()
    return [result_ok(outcome), ("the MD5 of the block matches", expected in shown, shown)]


def clipboard(outcome: Outcome, expected: str | None) -> Check:
    if not outcome.environment.get("capabilities", {}).get("clipboard_without_window"):
        return ("the clipboard holds the text", None,
                "not observable: this backend does not keep text set by a program without a window")
    text = outcome.meta.get("clipboard")
    if expected is None:
        return ("the clipboard holds the text", bool(text), repr((text or "")[:80]))
    return ("the clipboard holds the text", (text or "").strip() == expected.strip(), repr((text or "")[:80]))


def check_mbytes2(outcome: Outcome) -> list[Check]:
    block = DATA[:0x40]
    text = outcome.meta.get("clipboard") or ""
    body = text[text.find("{") + 1:text.rfind("}")] if "{" in text else ""
    values = bytes(int(token, 16) for token in re.findall(r"0x([0-9A-Fa-f]{2})\b", body))
    observed = clipboard(outcome, None)
    if observed[1] is not None:
        observed = ("the clipboard holds the block as C bytes", values == block, f"{len(values)} values")
    return [result_ok(outcome), observed]


def copyas_formats(block: bytes) -> list[str]:
    def printable(byte: int) -> str:
        return chr(byte) if 0x20 <= byte < 0x7F and chr(byte) not in "\\'\"" else f"\\x{byte:02x}"
    return [
        block.hex(),
        " ".join(f"{byte:02x}" for byte in block),
        "".join(f"\\x{byte:02x}" for byte in block),
        ", ".join(f"0x{byte:02x}" for byte in block),
        "".join(printable(byte) for byte in block),
        ", ".join(f"&H{byte:02X}" for byte in block),
    ]


def check_copyas(outcome: Outcome) -> list[Check]:
    expected = copyas_formats(DATA[0x10:0x20])
    shown = outcome.texts(0)
    return [result_ok(outcome),
            ("each format shows the block", shown == expected, f"shown {shown}"),
            clipboard(outcome, expected[3])]


def digests(data: bytes) -> list[str]:
    return [f"{zlib.crc32(data):08X}", hashlib.md5(data).hexdigest(), hashlib.sha1(data).hexdigest(),
            hashlib.sha256(data).hexdigest()]


def check_hashes(data: bytes) -> Callable[[Outcome], list[Check]]:
    def check(outcome: Outcome) -> list[Check]:
        shown = [line.lower() for line in outcome.texts(0)]
        expected = [value.lower() for value in digests(data)]
        return [result_ok(outcome), ("CRC-32, MD5, SHA-1 and SHA-256 match", shown == expected, f"shown {shown}")]
    return check


def check_bl_file(outcome: Outcome) -> list[Check]:
    written = outcome.written("block.out")
    return [result_ok(outcome), ("the file holds exactly the marked bytes", written == DATA[:0x40],
                                 f"{len(written)} bytes" if written is not None else "no block.out")]


def check_pe_time(outcome: Outcome) -> list[Check]:
    from datetime import datetime, timezone
    after = outcome.meta.get("input_after") or {}
    stamp = struct.unpack_from("<I", PE, E_LFANEW + 8)[0]
    expected = datetime.fromtimestamp(stamp, timezone.utc)
    modified = after.get("modified_utc") or ""
    try:
        seen = datetime.fromisoformat(modified.replace("Z", "+00:00"))
    except ValueError:
        seen = None
    return [result_ok(outcome),
            ("the file time is the link time", seen is not None and abs((seen - expected).total_seconds()) < 2,
             f"modified {modified}, link time {expected.isoformat()}"),
            ("the bytes stay the same", after.get("sha256") == hashlib.sha256(PE).hexdigest(), "")]


def reference_report(name: str) -> dict:
    """The checked-in native-helper result for an exact public module scenario."""
    document = json.loads(WINDOWS_HELPER_REFERENCE.read_text(encoding="utf-8"))
    found = [scenario["report"] for scenario in document["scenarios"] if scenario["name"] == name]
    if len(found) != 1:
        raise RuntimeError(f"the Windows helper evidence has {len(found)} {name!r} scenarios")
    return found[0]


def check_kiewtai(outcome: Outcome) -> list[Check]:
    report = outcome.report or {}
    expected = reference_report("kiewtai-pe")
    after = outcome.meta.get("input_after") or {}
    labels = report.get("labels") or []
    colors = report.get("colors") or []
    expected_labels = expected.get("labels") or []
    expected_colors = expected.get("colors") or []
    return [
        result_ok(outcome),
        ("the generated PE stays unchanged", after.get("sha256") == hashlib.sha256(PE).hexdigest(),
         f"sha256 {after.get('sha256')}"),
        ("every field name matches the native helper reference", labels == expected_labels,
         f"{len(labels)} labels, expected {len(expected_labels)}"),
        ("every field color range matches the native helper reference", colors == expected_colors,
         f"{len(colors)} colors, expected {len(expected_colors)}"),
    ]


def check_pe_split(outcome: Outcome) -> list[Check]:
    stub = outcome.written("dosstub.bin")
    text = (outcome.written("pe.exe.pe") or b"").decode("latin-1")
    fields = {
        "numSections": PE_SECTIONS,
        "entryPoint": struct.unpack_from("<I", PE, PE_OPTIONAL + 16)[0],
        "imageBase": struct.unpack_from("<I", PE, PE_OPTIONAL + 28)[0],
    }
    wrong = [name for name, value in fields.items() if not re.search(rf"\b{name}\s+0x{value:x}\b", text)]
    return [result_ok(outcome),
            ("the DOS stub file holds the stub", stub == PE[:E_LFANEW], f"{len(stub or b'')} bytes"),
            ("the map names the header fields", bool(text) and not wrong, f"wrong or missing {wrong}" if wrong else "")]


def check_locate(outcome: Outcome) -> list[Check]:
    text = (outcome.written("Locate.txt") or b"").decode("latin-1")
    return [result_ok(outcome), ("the saved location has the offset and the comment",
                                 bool(re.search(r"^20 ;;hiewbie probe\s*$", text, re.MULTILINE)),
                                 text.strip().splitlines()[-1] if text.strip() else "no Locate.txt")]


def typed_keys(outcome: Outcome) -> list[tuple[bool, int, int]] | None:
    """The key records the module typed, as (pressed, virtual key, control state).

    hiewbie takes them from the console when the module ends and reports them
    (`console_keys`, #592); an older build leaves them, and the runner reads
    them after the run. None when neither can be observed.
    """
    report = outcome.report or {}
    if report.get("console_keys") is not None:
        return [(key["pressed"], int(key["virtual_key"], 16), int(key["control"], 16))
                for key in report["console_keys"]]
    if not outcome.environment.get("capabilities", {}).get("console_input"):
        return None
    found = []
    for key in outcome.meta.get("keys") or []:
        match = re.match(r"vk=([0-9A-F]+) down=(\d) ctrl=([0-9A-F]+)", key)
        if match:
            found.append((match.group(2) == "1", int(match.group(1), 16), int(match.group(3), 16)))
    return found


def check_keys(outcome: Outcome) -> list[Check]:
    keys = typed_keys(outcome)
    if keys is None:
        return [result_ok(outcome), ("Ctrl+Backspace reaches the editor's console", None,
                                     "not observable: this backend has no console input to read back")]
    found = any(pressed and key == 0x08 and control & 0x000C for pressed, key, control in keys)
    shown = [f"{key:02X}{' down' if pressed else ' up'} {control:04X}" for pressed, key, control in keys]
    return [result_ok(outcome), ("Ctrl+Backspace reaches the editor's console", found, f"keys {shown}")]


def check_menu_offered(outcome: Outcome) -> list[Check]:
    return [result_ok(outcome), ("the module shows its menu", bool(outcome.exchange(0)), "")]


# What CURSOR's Enable does to the probe screen of --run-hem, light gray on
# blue (17h) with the cursor attribute 71h at row 3, columns 10 and 11: it adds
# its default mask 28h to the cursor row, as in HIEW 8.63, where the Hex cursor
# row 1Bh/71h becomes 3Bh/79h.
CURSOR_CHANGES = [{"row": 3, "first": 1, "last": 9, "attribute": "3F"},
                  {"row": 3, "first": 10, "last": 11, "attribute": "79"},
                  {"row": 3, "first": 12, "last": 78, "attribute": "3F"}]


def hooks_of(outcome: Outcome) -> list[str]:
    return list((outcome.report or {}).get("hooks") or [])


def check_cursor(outcome: Outcome) -> list[Check]:
    changes = (outcome.report or {}).get("screen_changes")
    return [result_ok(outcome),
            ("the module hooks WriteConsoleOutputW", "WriteConsoleOutputW" in hooks_of(outcome),
             f"hooks {hooks_of(outcome)}"),
            ("the cursor row of the probe screen gets the mask 28h", changes == CURSOR_CHANGES, f"changes {changes}")]


# What KBD_CYR does to the key probe of --run-hem once Ctrl+Shift is its
# switch: after Left Ctrl+Shift, the F key types A0h, the CP866 code of the
# Cyrillic letter on that key, press and release alike. HIEW 8.63 with the
# module enters A0h for the same keys in Hex edit mode.
KBD_CYR_CHANGES = [{"index": 6, "virtual_key": "46", "pressed": True, "before": "66", "after": "A0"},
                   {"index": 7, "virtual_key": "46", "pressed": False, "before": "66", "after": "A0"}]


def key_changes_of(outcome: Outcome) -> list[dict]:
    return list((outcome.report or {}).get("key_changes") or [])


def check_kbd_cyr(outcome: Outcome) -> list[Check]:
    changes = key_changes_of(outcome)
    return [result_ok(outcome),
            ("the module shows its menu", bool(outcome.exchange(0)), ""),
            ("the module hooks ReadConsoleInputA", "ReadConsoleInputA" in hooks_of(outcome),
             f"hooks {hooks_of(outcome)}"),
            ("after Left Ctrl+Shift the F key types A0h", changes == KBD_CYR_CHANGES, f"changes {changes}")]


def check_sdk_hem2hem(outcome: Outcome) -> list[Check]:
    report = outcome.report or {}
    peers = report.get("peers") or []
    peer_summary = [
        {key: value for key, value in peer.items() if key != "path"}
        for peer in peers
    ]
    calls = report.get("hem2hem") or []
    message = outcome.exchange(1)
    return [
        result_ok(outcome),
        ("Sample2 is loaded as a Hem2Hem-only peer",
         len(peers) == 1 and peers[0].get("short_name") == "Sample TWO"
         and peers[0].get("sha256") == "8e921da3a7a1c607dc562c6d8634fa76900a0b8406596e2db31d8ffe2eac6b0d",
         repr(peer_summary)),
        ("Sample1 resolves Sample2's gate",
         calls == [{"requested": "SAMPLE TWO", "result": 0}], repr(calls)),
        ("Sample2 receives Sample1's text",
         message.get("service") == "Message"
         and message.get("title") == " SAMPLE NUMBER TWO "
         and message.get("text") == ["Hello from sample ONE!"],
         repr(message)),
        ("the provider call proposes no edit", report.get("proposed_edit") is None,
         repr(report.get("proposed_edit"))),
    ]


def catalog_checks(case: catalog.Case) -> Callable[[Outcome], list[Check]]:
    def run(outcome: Outcome) -> list[Check]:
        observable = outcome.environment.get("capabilities", {}).get("clipboard_without_window", False)
        checks = catalog.observations(case, outcome.report or {}, outcome.copy,
                                      (outcome.meta.get("input_after") or {}).get("sha256"),
                                      outcome.meta.get("clipboard"), observable)
        checks.append(("no extra files", not outcome.files, f"{len(outcome.files)} files"))
        return checks

    return run


SCENARIOS = [
    *(Scenario(case.name, case.variant, list(case.arguments), case.input_name, catalog_checks(case),
               copy=case.copy) for case in catalog.CASES.values()),
    Scenario("crack", "dosprog-crack", ["--mode", "hex", *answers(
        "text:{work}orig.bin", "text:orig.bin.CRK", "text:Differences between orig.bin and data.bin", "Esc")],
        "data.bin", check_crack, extras=["orig.bin"]),
    Scenario("goto-pe-header", "dosprog-goto", ["--mode", "code", *answers("2")], "pe.exe",
             check_offset(E_LFANEW)),
    Scenario("goto-checksum", "dosprog-goto", ["--mode", "code", *answers("4")], "pe.exe",
             check_offset(PE_OPTIONAL + 64)),
    Scenario("goto-sections", "dosprog-goto", ["--mode", "code", *answers("7")], "pe.exe", check_offset(PE_TABLE)),
    Scenario("pe-rwe", "dosprog-pe-rwe", ["--mode", "code", *answers("Enter", "Esc")], "pe.exe", check_rwe,
             copy=True),
    Scenario("pe-tails", "dosprog-pe-tails", ["--mode", "code", *answers("Enter", "Esc")], "pe.exe", check_tails,
             copy=True),
    Scenario("pe-tail", "dosprog-pe-tail", ["--mode", "code", "--offset", reference.pe_tail(PE), *answers("Esc")],
             "pe.exe", check_tail),
    Scenario("pe-hints", "dosprog-pe-hints", ["--mode", "code", *answers("Enter", "Esc")], "pe.exe", check_hints,
             copy=True),
    Scenario("pe-ovl-goto", "dosprog-pe-ovl", ["--mode", "hex", *answers("4")], "pe-ovl.exe", check_offset(len(PE))),
    Scenario("pe-ovl-save", "dosprog-pe-ovl", ["--mode", "hex", *answers("3", "Enter")], "pe-ovl.exe",
             check_overlay_save),
    Scenario("pe-ovl-strip", "dosprog-pe-ovl", ["--mode", "hex", *answers("1")], "pe-ovl.exe", check_overlay_strip,
             copy=True),
    Scenario("pe-aslr", "dosprog-pe-aslr", ["--mode", "code", *answers("Enter", "Esc")], "pe.exe", check_aslr,
             copy=True),
    Scenario("block-xor", "dosprog-block", ["--mode", "hex", "--extension-block", "10:20", *answers("1", "hex:5A")],
             "data.bin", check_block_xor, copy=True),
    Scenario("bl-md5", "dosprog-bl-md5", ["--mode", "hex", "--extension-block", "10:20", *answers("Esc")],
             "data.bin", check_md5),
    Scenario("mbytes2", "dosprog-mbytes2", ["--mode", "hex", "--extension-block", "0:40", *answers("1", "1")],
             "data.bin", check_mbytes2, post=["clipboard"]),
    Scenario("kbd-cyr", "dosprog-kbd-cyr", ["--mode", "hex", *answers("1")], "data.bin", check_kbd_cyr),
    Scenario("pe-split", "dosprog-pe-split", ["--mode", "code", *answers("1", "Esc")], "pe.exe", check_pe_split),
    Scenario("bl-file", "dosprog-bl-file", ["--mode", "hex", "--extension-block", "0:40",
                                            *answers("text:block.out", "Esc")], "data.bin", check_bl_file),
    Scenario("pe-time", "dosprog-pe-time", ["--mode", "code", *answers("1", "Enter", "Esc")], "pe.exe",
             check_pe_time),
    Scenario("pe-win9x", "dosprog-pe-win9x", ["--mode", "code", *answers("Enter", "Esc")], "pe.exe", check_win9x,
             copy=True),
    Scenario("locate", "dosprog-locate", ["--mode", "hex", "--offset", "20", *answers("2", "text:hiewbie probe")],
             "data.bin", check_locate),
    Scenario("cursor", "dosprog-cursor", ["--mode", "hex", *answers("1")], "data.bin", check_cursor),
    Scenario("svd-copyas", "svd-copyas", ["--mode", "hex", "--extension-block", "10:20", *answers("4")], "data.bin",
             check_copyas, post=["clipboard"]),
    Scenario("svd-hashes-block", "svd-hashes", ["--mode", "hex", "--extension-block", "10:20", *answers("Esc")],
             "data.bin", check_hashes(DATA[0x10:0x20])),
    Scenario("svd-hashes-file", "svd-hashes", ["--mode", "code", *answers("Esc")], "pe.exe", check_hashes(PE)),
    Scenario("svd-keyhelp", "svd-keyhelp", ["--mode", "hex", *answers("2")], "data.bin", check_keys,
             post=["keys"]),
    Scenario("merces-copyas", "merces-copyas", ["--mode", "hex", "--extension-block", "10:20", *answers("4")],
             "data.bin", check_copyas, post=["clipboard"]),
    Scenario("merces-hashes-block", "merces-hashes",
             ["--mode", "hex", "--extension-block", "10:20", *answers("Esc")], "data.bin",
             check_hashes(DATA[0x10:0x20])),
    Scenario("merces-hashes-file", "merces-hashes", ["--mode", "code", *answers("Esc")], "pe.exe", check_hashes(PE)),
    Scenario("taviso-hiewkey", "taviso-hiewkey", ["--mode", "hex", *answers("2")], "data.bin", check_keys,
             post=["keys"]),
    Scenario("taviso-kiewtai-pe", "taviso-kiewtai", ["--mode", "hex", *answers("69", "Esc", "Esc", "Esc")],
             "pe.exe", check_kiewtai),
    Scenario("hiew-sdk-hem2hem", "hiew-sdk-samples",
             ["--mode", "hex", "--extension-block", "10:20", *answers("4", "Enter")],
             "data.bin", check_sdk_hem2hem, peers=["Compliled/Sample2.hem"]),
]


@dataclass
class Cause:
    category: str
    text: str
    established: bool
    issues: list[int]
    signature: Callable[[Outcome], bool]


# Causes established for failures that a variant shows; a failure that does
# not match its signature stays unexplained. Categories: cpu-emulation,
# pe-loading, winapi, hem-api, interface, hiew-internals.
CAUSES = {
    "dosprog-kbd-cyr": Cause(
        "hiew-internals",
        "The module translates the keys HIEW reads: it replaces ReadConsoleInputA in the first import descriptor "
        "of the program and reads keys through its own import, which PECompact fills as the module unpacks. The "
        "probe keys reach the hook only when the helper finds that import and gives it the keys.",
        True, [598], lambda outcome: "ReadConsoleInputA" in hooks_of(outcome) and not key_changes_of(outcome)),
    "dosprog-cursor": Cause(
        "hiew-internals",
        "The module highlights the cursor row by replacing WriteConsoleOutputW in the first import descriptor of "
        "the program, and reports \"Unsupported version of HIEW32.EXE\" when it finds no such slot.",
        True, [597], lambda outcome: "Unsupported version of HIEW32.EXE" in str((outcome.report or {}).get("error"))),
    "svd-keyhelp": Cause(
        "interface",
        "The module writes the chosen key with WriteConsoleInputA to its standard input, from a thread after it "
        "returns. The helper points standard input at NUL and unloads the module at once, so the key is lost; in "
        "HIEW 8.63 Ctrl+Backspace opens the file history.",
        True, [592], lambda outcome: not typed_keys(outcome)),
    "taviso-hiewkey": Cause(
        "interface",
        "The module writes the chosen key with WriteConsoleInputA to its standard input, from a thread after it "
        "returns. The helper points standard input at NUL and unloads the module at once, so the key is lost; in "
        "HIEW 8.63 Ctrl+Backspace opens the file history.",
        True, [592], lambda outcome: not typed_keys(outcome)),
}

EXCLUDED_NOTE = "excluded from support: SECTOR reads disk sectors, which needs raw disk access"


def manifest() -> dict:
    return json.loads(corpus.MANIFEST.read_text(encoding="utf-8"))


def module_of(variant: dict) -> dict:
    modules = [module for module in variant["modules"] if module.get("kind", "module") == "module"]
    selected = variant.get("entry_module")
    if selected:
        matches = [module for module in modules if module["path"] == selected]
        if len(matches) != 1:
            raise SystemExit(f"{variant['id']}: entry module {selected!r} is not unique")
        return matches[0]
    if len(modules) != 1:
        raise SystemExit(f"{variant['id']}: expected one module, found {len(modules)}")
    return modules[0]


def prepared_variants(cache: Path) -> dict[str, Path]:
    """Verify every file of each included variant before any module runs."""
    folders = {}
    for variant in manifest()["variants"]:
        if variant["support"] == "excluded":
            continue
        folder = cache / "variants" / variant["id"]
        for entry in variant["files"]:
            path = folder / entry["path"]
            if not path.is_file():
                raise SystemExit(f"preparation error: {variant['id']} has no {entry['path']}; run hem_corpus.py prepare")
            if corpus.sha256(path.read_bytes()) != entry["sha256"]:
                raise SystemExit(f"preparation error: {variant['id']}/{entry['path']} changed; run hem_corpus.py prepare")
        folders[variant["id"]] = folder
    return folders


def scenario_records(variants: dict[str, dict]) -> list[dict]:
    records = []
    for scenario in SCENARIOS:
        module = module_of(variants[scenario.variant])
        records.append({
            "name": scenario.name,
            "variant": scenario.variant,
            "module": "Hem\\" + scenario.variant + "\\" + module["path"].replace("/", "\\"),
            "peers": [peer.replace("/", "\\") for peer in scenario.peers],
            "arguments": scenario.arguments,
            "input": scenario.input,
            "extras": scenario.extras,
            "copy": scenario.copy,
            "post": scenario.post,
        })
    return records


# The Windows runner. It runs each scenario in its own folder with copies of
# its inputs, keeps the report, the edited copy and every file the module
# left in the scenario folder, the program folder or the module's folder, and
# probes what the environment lets a check observe.
RUN_SCRIPT = r"""param([string]$Only = '')
$ErrorActionPreference = 'Continue'
$Root = $PSScriptRoot
$Out = Join-Path $Root 'out'
if (Test-Path -LiteralPath $Out) { Remove-Item -LiteralPath $Out -Recurse -Force }
New-Item -ItemType Directory -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
public static class Probe {
    [StructLayout(LayoutKind.Explicit, Size = 20)]
    public struct Record {
        [FieldOffset(0)] public ushort EventType;
        [FieldOffset(4)] public int KeyDown;
        [FieldOffset(8)] public ushort RepeatCount;
        [FieldOffset(10)] public ushort VirtualKeyCode;
        [FieldOffset(12)] public ushort VirtualScanCode;
        [FieldOffset(14)] public ushort Character;
        [FieldOffset(16)] public uint ControlKeyState;
    }
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll")] static extern bool FlushConsoleInputBuffer(IntPtr handle);
    [DllImport("kernel32.dll")] static extern bool GetNumberOfConsoleInputEvents(IntPtr handle, out uint count);
    [DllImport("kernel32.dll")] static extern bool ReadConsoleInputW(IntPtr handle, [Out] Record[] records, uint length, out uint read);
    [DllImport("kernel32.dll")] static extern bool WriteConsoleInputW(IntPtr handle, Record[] records, uint length, out uint written);
    [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32.dll")] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern IntPtr SetClipboardData(uint format, IntPtr data);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("kernel32.dll")] static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr memory);
    static IntPtr Input() { return CreateFileW("CONIN$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero); }
    public static void Flush() { var input = Input(); FlushConsoleInputBuffer(input); CloseHandle(input); }
    public static string[] Keys() {
        var found = new List<string>();
        var input = Input();
        uint count;
        if (GetNumberOfConsoleInputEvents(input, out count) && count > 0) {
            var records = new Record[count];
            uint read;
            if (ReadConsoleInputW(input, records, count, out read)) {
                for (int index = 0; index < read; index++) {
                    if (records[index].EventType != 1) continue;
                    found.Add(String.Format("vk={0:X2} down={1} ctrl={2:X4}", records[index].VirtualKeyCode,
                        records[index].KeyDown != 0 ? 1 : 0, records[index].ControlKeyState));
                }
            }
        }
        CloseHandle(input);
        return found.ToArray();
    }
    // Writes a key to the console input and reads it back.
    public static bool ConsoleInput() {
        Flush();
        var input = Input();
        var record = new Record { EventType = 1, KeyDown = 1, RepeatCount = 1, VirtualKeyCode = 0x41, Character = 0x41 };
        uint written;
        bool wrote = WriteConsoleInputW(input, new[] { record }, 1, out written) && written == 1;
        CloseHandle(input);
        if (!wrote) return false;
        foreach (var key in Keys()) if (key.StartsWith("vk=41 down=1")) return true;
        return false;
    }
    // Sets text as CopyAs does: OpenClipboard(NULL), EmptyClipboard, SetClipboardData(CF_TEXT).
    public static bool ClipboardWithoutWindow(string text) {
        var bytes = Encoding.ASCII.GetBytes(text + "\0");
        var memory = GlobalAlloc(2, (UIntPtr)bytes.Length);
        var pointer = GlobalLock(memory);
        Marshal.Copy(bytes, 0, pointer, bytes.Length);
        GlobalUnlock(memory);
        if (!OpenClipboard(IntPtr.Zero)) return false;
        bool set = EmptyClipboard() && SetClipboardData(1, memory) != IntPtr.Zero;
        CloseClipboard();
        return set;
    }
    static uint U32(byte[] data, int at) { return BitConverter.ToUInt32(data, at); }
    // The index of a name in the export name table of a DLL, as an import hint.
    public static int ExportIndex(string path, string name) {
        var data = File.ReadAllBytes(path);
        int header = (int)U32(data, 0x3C), optional = header + 24;
        int sections = BitConverter.ToUInt16(data, header + 6);
        int table = optional + BitConverter.ToUInt16(data, header + 20);
        int directories = optional + (BitConverter.ToUInt16(data, optional) == 0x20B ? 112 : 96);
        Func<uint, int> offset = rva => {
            for (int index = 0; index < sections; index++) {
                int at = table + 40 * index;
                uint size = Math.Max(U32(data, at + 8), U32(data, at + 16)), address = U32(data, at + 12);
                if (rva >= address && rva < address + size) return (int)(rva - address + U32(data, at + 20));
            }
            return -1;
        };
        int exports = offset(U32(data, directories));
        int count = (int)U32(data, exports + 24), names = offset(U32(data, exports + 32));
        for (int index = 0; index < count; index++) {
            int at = offset(U32(data, names + 4 * index)), end = Array.IndexOf(data, (byte)0, at);
            if (Encoding.ASCII.GetString(data, at, end - at) == name) return index;
        }
        return -1;
    }
}
'@

function Quote([string[]]$Arguments) {
    ($Arguments | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }) -join ' '
}
function Snapshot([string]$Folder, [bool]$Deep) {
    $map = @{}
    if (Test-Path -LiteralPath $Folder) {
        $items = if ($Deep) { Get-ChildItem -LiteralPath $Folder -File -Recurse } else { Get-ChildItem -LiteralPath $Folder -File }
        foreach ($item in $items) { $map[$item.FullName] = "$($item.Length) $($item.LastWriteTimeUtc.Ticks)" }
    }
    $map
}
function Hash([string]$Path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant() }

$version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Set-Clipboard -Value 'hiewbie clipboard probe'
$ole = (Get-Clipboard -Raw) -eq 'hiewbie clipboard probe'
[System.Windows.Forms.Clipboard]::Clear()
$plain = [Probe]::ClipboardWithoutWindow('hiewbie plain probe') -and ((Get-Clipboard -Raw) -eq 'hiewbie plain probe')
[System.Windows.Forms.Clipboard]::Clear()
$console = [Probe]::ConsoleInput()
$kernel = Join-Path $env:windir 'SysWOW64\kernel32.dll'
$environment = [ordered]@{
    root = $Root
    os = "$($version.ProductName) $($version.DisplayVersion), build $($version.CurrentBuild).$($version.UBR), $env:PROCESSOR_ARCHITECTURE"
    desktop = [Environment]::UserInteractive
    programs = [ordered]@{
        'hiewbie.exe' = Hash (Join-Path $Root 'hiewbie.exe')
        'hiewbie-hem-host.exe' = Hash (Join-Path $Root 'hiewbie-hem-host.exe')
    }
    capabilities = [ordered]@{ clipboard = $ole; clipboard_without_window = $plain; console_input = $console }
    import_hints = [ordered]@{
        ExitProcess = [Probe]::ExportIndex($kernel, 'ExitProcess')
        GetModuleHandleA = [Probe]::ExportIndex($kernel, 'GetModuleHandleA')
    }
}
$environment | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $Out 'environment.json')

$Editor = Join-Path $Root 'hiewbie.exe'
$Scenarios = Get-Content -Raw -LiteralPath (Join-Path $Root 'scenarios.json') | ConvertFrom-Json
foreach ($scenario in $Scenarios) {
    if ($Only -and $scenario.name -ne $Only) { continue }
    $dir = Join-Path $Out $scenario.name
    $work = Join-Path $Root ('work\' + $scenario.name)
    New-Item -ItemType Directory -Force -Path $dir, $work | Out-Null
    foreach ($name in @($scenario.input) + @($scenario.extras)) {
        if ($name) { Copy-Item -LiteralPath (Join-Path $Root "inputs\$name") -Destination $work }
    }
    $module = Join-Path $Root $scenario.module
    $moduleFolder = Split-Path -Parent $module
    $areas = @(@('work', $work, $true), @('program', $Root, $false), @('module', $moduleFolder, $true))
    $before = @{}
    foreach ($area in $areas) { $before[$area[0]] = Snapshot $area[1] $area[2] }
    if ($scenario.post -contains 'clipboard') { [System.Windows.Forms.Clipboard]::Clear() }
    if ($scenario.post -contains 'keys') { [Probe]::Flush() }
    $arguments = @('--run-hem', $module, '--json')
    foreach ($peer in @($scenario.peers)) {
        $arguments += @('--hem-peer', (Join-Path $Root ("Hem\" + $scenario.variant + "\" + $peer)))
    }
    $arguments += @($scenario.arguments | ForEach-Object { $_.Replace('{work}', $work + '\') })
    if ($scenario.copy) { $arguments += @('--extension-copy', (Join-Path $dir 'copy.bin')) }
    $arguments += (Join-Path $work $scenario.input)
    $started = Get-Date
    $process = Start-Process -FilePath $Editor -ArgumentList (Quote $arguments) -WorkingDirectory $work -NoNewWindow -Wait `
        -PassThru -RedirectStandardOutput (Join-Path $dir 'report.json') -RedirectStandardError (Join-Path $dir 'stderr.txt')
    $meta = [ordered]@{ name = $scenario.name; exit_code = $process.ExitCode
                        seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1) }
    if ($scenario.post -contains 'clipboard') { $meta.clipboard = [string](Get-Clipboard -Raw) }
    if ($scenario.post -contains 'keys') { $meta.keys = @([Probe]::Keys()) }
    $inputPath = Join-Path $work $scenario.input
    $item = Get-Item -LiteralPath $inputPath
    $meta.input_after = [ordered]@{ size = $item.Length; sha256 = Hash $inputPath
                                   modified_utc = $item.LastWriteTimeUtc.ToString('yyyy-MM-ddTHH:mm:ssZ') }
    $files = @()
    foreach ($area in $areas) {
        $now = Snapshot $area[1] $area[2]
        foreach ($path in $now.Keys) {
            if ($before[$area[0]][$path] -eq $now[$path]) { continue }
            if ($area[0] -eq 'work' -and ((Split-Path -Leaf $path) -eq $scenario.input)) { continue }
            $relative = $path.Substring($area[1].Length).TrimStart('\')
            $target = Join-Path $dir ('files\' + $area[0] + '\' + $relative)
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
            Copy-Item -LiteralPath $path -Destination $target
            $files += ($area[0] + '/' + $relative.Replace('\', '/'))
            if ($area[0] -ne 'work') { Remove-Item -LiteralPath $path -Force }
        }
    }
    $meta.files = $files
    $meta | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $dir 'meta.json')
    Write-Host "$($scenario.name) exit $($process.ExitCode)"
}
"""

RUN_COMMAND = ("@echo off\r\ncd /d \"%~dp0\"\r\n"
               "powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0run.ps1\" %*\r\n"
               "tar -cf out.tar out\r\n")


def write_inputs(folder: Path) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    for name, data in INPUTS.items():
        (folder / name).write_bytes(data)


def input_after(path: Path) -> dict:
    """Record bytes and file time on the same terms as the Windows runner."""
    from datetime import datetime, timezone

    data = path.read_bytes()
    modified = datetime.fromtimestamp(path.stat().st_mtime, timezone.utc)
    return {"size": len(data), "sha256": corpus.sha256(data),
            "modified_utc": modified.strftime("%Y-%m-%dT%H:%M:%SZ")}


def kit(target: Path, output: Path, cache: Path) -> Path:
    folders = prepared_variants(cache)
    variants = {variant["id"]: variant for variant in manifest()["variants"]}
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    shutil.copyfile(target / "x86_64-pc-windows-msvc/release/hiewbie.exe", output / "hiewbie.exe")
    shutil.copyfile(target / "i686-pc-windows-msvc/release/hiewbie-hem-host.exe", output / "hiewbie-hem-host.exe")
    for name in sorted({scenario.variant for scenario in SCENARIOS}):
        shutil.copytree(folders[name], output / "Hem" / name)
    write_inputs(output / "inputs")
    (output / "scenarios.json").write_text(json.dumps(scenario_records(variants), indent=2) + "\n", encoding="utf-8")
    (output / "run.ps1").write_text(RUN_SCRIPT.replace("\n", "\r\n"), encoding="utf-8-sig")
    (output / "run.cmd").write_bytes(RUN_COMMAND.encode("ascii"))
    return output


def windows(arguments: argparse.Namespace) -> None:
    docker = ["docker", "--context", arguments.context]
    name = f"hiewbie-hem-corpus-{os.getpid()}"
    with tempfile.TemporaryDirectory(prefix="hem-corpus-") as scratch:
        folder = kit(arguments.target, Path(scratch) / "kit", arguments.cache)
        subprocess.run([*docker, "create", "--name", name, "--isolation", "hyperv", "--network", "none",
                        "mcr.microsoft.com/windows/servercore:ltsc2022", "cmd", "/c", "C:\\probe\\run.cmd"],
                       check=True, stdout=subprocess.DEVNULL)
        try:
            subprocess.run([*docker, "cp", f"{folder}/.", f"{name}:/probe"], check=True)
            subprocess.run([*docker, "start", name], check=True, stdout=subprocess.DEVNULL)
            subprocess.run([*docker, "wait", name], check=True, stdout=subprocess.DEVNULL)
            # A Hyper-V container hands out one file more reliably than a folder.
            subprocess.run([*docker, "cp", f"{name}:/probe/out.tar", f"{scratch}/out.tar"], check=True)
        finally:
            subprocess.run([*docker, "rm", "-f", name], check=False, stdout=subprocess.DEVNULL)
        subprocess.run(["tar", "-xf", f"{scratch}/out.tar", "-C", scratch], check=True)
        environment = json.loads(Path(scratch, "out/environment.json").read_text(encoding="utf-8-sig"))
        environment["container"] = ("mcr.microsoft.com/windows/servercore:ltsc2022, Hyper-V isolation, no network, "
                                    f"Docker context {arguments.context}")
        Path(scratch, "out/environment.json").write_text(json.dumps(environment, indent=2), encoding="utf-8")
        if arguments.keep:
            shutil.copytree(Path(scratch) / "out", arguments.keep, dirs_exist_ok=True)
        reduce(Path(scratch) / "out", "windows-x64-hyperv", arguments.commit)


def local_programs(backend: str, editor: Path, helper: Path) -> dict[str, str]:
    """Keep the editor, actual helper, and macOS execution environment together."""
    programs = {}
    for binary in (editor, helper):
        if not binary.is_file():
            raise SystemExit(f"missing executable for {backend}: {binary.name}")
        if backend.startswith("macos-"):
            expected = backend.removeprefix("macos-")
            if sys.platform != "darwin" or os.uname().machine != expected:
                raise SystemExit(f"{backend} requires a matching native or translated Python process")
            archs = subprocess.check_output(["lipo", "-archs", str(binary)], text=True).split()
            if expected not in archs:
                raise SystemExit(f"{binary.name} has no {expected} slice for {backend}")
        programs[binary.name] = corpus.sha256(binary.read_bytes())
    return programs


def local(arguments: argparse.Namespace) -> None:
    folders = prepared_variants(arguments.cache)
    variants = {variant["id"]: variant for variant in manifest()["variants"]}
    hiewbie = arguments.hiewbie.resolve()
    helper = hiewbie.with_name("hiewbie-hem-portable-host")
    programs = local_programs(arguments.backend, hiewbie, helper)
    child_env = {**os.environ, "HIEWBIE_HEM_HOST": str(helper)}
    with tempfile.TemporaryDirectory(prefix="hem-corpus-") as scratch:
        root = Path(scratch)
        write_inputs(root / "inputs")
        out = root / "out"
        out.mkdir()
        environment = {
            "root": str(root),
            "os": f"{os.uname().sysname} {os.uname().release}, {os.uname().machine}",
            "desktop": False,
            "programs": programs,
            # The portable helper copies guest clipboard text into the
            # headless report instead of mutating the desktop clipboard.
            "capabilities": {"clipboard_without_window": True},
            "import_hints": PORTABLE_IMPORT_HINTS,
        }
        if sys.platform == "darwin" and os.uname().machine == "x86_64":
            translation = subprocess.run(
                ["sysctl", "-n", "sysctl.proc_translated"], capture_output=True, text=True, check=False
            )
            if translation.returncode == 0 and translation.stdout.strip() == "1":
                environment["execution"] = "Rosetta 2 on Apple silicon"
        (out / "environment.json").write_text(json.dumps(environment, indent=2), encoding="utf-8")
        for record in scenario_records(variants):
            directory = out / record["name"]
            work = root / "work" / record["name"]
            directory.mkdir()
            work.mkdir(parents=True)
            for name in [record["input"], *record["extras"]]:
                shutil.copyfile(root / "inputs" / name, work / name)
            module = folders[record["variant"]] / module_of(variants[record["variant"]])["path"]
            command = [str(hiewbie), "--run-hem", str(module), "--json",
                       *(item for peer in record["peers"]
                         for item in ("--hem-peer", str(folders[record["variant"]] / peer.replace("\\", "/")))),
                       *(part.replace("{work}", f"{work}{os.sep}") for part in record["arguments"])]
            if record["copy"]:
                command += ["--extension-copy", str(directory / "copy.bin")]
            command.append(str(work / record["input"]))
            done = subprocess.run(command, cwd=work, env=child_env, capture_output=True, timeout=300)
            (directory / "report.json").write_bytes(done.stdout)
            (directory / "stderr.txt").write_bytes(done.stderr)
            after = input_after(work / record["input"])
            files = []
            for path in sorted(work.rglob("*")):
                if path.is_file() and path.name not in {record["input"], *record["extras"]}:
                    target = directory / "files/work" / path.relative_to(work)
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(path, target)
                    files.append("work/" + path.relative_to(work).as_posix())
            meta = {"name": record["name"], "exit_code": done.returncode,
                    "input_after": after, "files": files}
            try:
                report = json.loads(done.stdout)
            except (UnicodeDecodeError, ValueError):
                report = {}
            if isinstance(report.get("clipboard"), str):
                meta["clipboard"] = report["clipboard"]
            (directory / "meta.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")
        reduce(out, arguments.backend, arguments.commit)


def read_json(path: Path) -> dict | None:
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return None


def outcome_of(out: Path, scenario: Scenario, environment: dict) -> Outcome:
    directory = out / scenario.name
    files = {}
    root = directory / "files"
    if root.is_dir():
        for path in sorted(root.rglob("*")):
            if path.is_file():
                files[path.relative_to(root).as_posix()] = path.read_bytes()
    copy = directory / "copy.bin"
    stderr = directory / "stderr.txt"
    return Outcome(
        report=read_json(directory / "report.json"),
        stderr=stderr.read_text(encoding="utf-8", errors="replace").strip() if stderr.exists() else "",
        meta=read_json(directory / "meta.json") or {},
        copy=copy.read_bytes() if copy.exists() else None,
        files=files,
        environment=environment,
    )


REFUSED = ("does not support", "needs a marked block", "does not accept", "is not offered")
LOAD_FAILED = (
    "could not load",
    "during initialization",
    "not a 32-bit DLL",
    "is missing",
    "exports no Hem_Load",
    "has no PE header",
)
NO_BACKEND = ("run only on Windows", "cannot start", "no HEM backend")


def stages_of(variant: dict, outcomes: list[tuple[Scenario, Outcome]], cause: Cause | None) -> tuple[list[dict], dict | None]:
    """The seven stages of one variant on one backend, and the cause that applies."""
    module = module_of(variant)
    recognized = module.get("machine") == "x86" and module.get("dll") and module.get("hem_entry")
    stages = [
        ("passed", "the archive and every file match the manifest's SHA-256"),
        ("passed" if recognized else "failed",
         f"{module.get('machine')} {'DLL' if module.get('dll') else 'image'} "
         f"{'exporting Hem_Load' if module.get('hem_entry') else 'without Hem_Load'}"),
    ]
    per_scenario = []
    applied = None
    for scenario, outcome in outcomes:
        report, error = outcome.report, str((outcome.report or {}).get("error") or outcome.stderr)
        row: list[tuple[str, str]] = []
        if report is None or not (report.get("module") or {}).get("name"):
            if any(text in outcome.stderr for text in NO_BACKEND):
                row.append(("blocked", outcome.stderr))
            elif any(text in outcome.stderr for text in LOAD_FAILED):
                row.append(("failed", outcome.stderr))
            elif "Hem_Load" in outcome.stderr:
                row += [("passed", "loaded"), ("failed", outcome.stderr)]
            elif any(text in outcome.stderr for text in REFUSED):
                row += [("passed", "loaded"), ("passed", "initialized"), ("failed", outcome.stderr)]
            else:
                row.append(("failed", outcome.stderr or "no report"))
        else:
            row += [("passed", "loaded"), ("passed", f"{report['module']['name']} {report['module'].get('version')}"),
                    ("passed", "the registration accepts the mode, the file and the block")]
            crashed = "crashed" in error or "did not return" in error or "was stopped" in error
            matched = cause is not None and cause.signature(outcome)
            ran = report.get("result") is not None and not crashed
            if not ran:
                row.append(("failed", error))
            elif matched and cause.category == "hiew-internals":
                # A module that returned without an error is named by the
                # console functions it hooked.
                row.append(("blocked", error or f"result {report.get('result')}, hooks {report.get('hooks') or []}"))
                applied = cause
            else:
                row.append(("passed", f"result {report.get('result')}"))
                checks = scenario.check(outcome)
                failed = [f"{name}: {detail}" for name, passed, detail in checks if passed is False]
                unobservable = [f"{name}: {detail}" for name, passed, detail in checks if passed is None]
                if failed:
                    row.append(("failed", "; ".join(failed)))
                    if matched:
                        applied = cause
                elif unobservable:
                    row.append(("blocked", "; ".join(unobservable)))
                else:
                    row.append(("passed", "; ".join(name for name, _, _ in checks)))
        per_scenario.append(row)
    for index in range(2, 7):
        cells = [row[index - 2] if index - 2 < len(row) else ("not_run", "an earlier stage stopped it")
                 for row in per_scenario]
        status = next(status for status in WORST if any(cell[0] == status for cell in cells))
        details = sorted({cell[1] for cell in cells if cell[0] == status})
        stages.append((status, " | ".join(details)[:600]))
    return ([{"stage": index + 1, "name": STAGES[index], "status": status, "detail": detail}
             for index, (status, detail) in enumerate(stages)],
            applied)


def overall(stages: list[dict]) -> str:
    for stage in stages:
        if stage["status"] != "passed":
            return stage["status"]
    return "passed"


def scenario_summary(scenario: Scenario, outcome: Outcome) -> dict:
    report = outcome.report or {}
    checks = []
    if (report.get("module") or {}).get("name") and report.get("result") is not None:
        checks = [{"name": name, "passed": passed, "detail": detail[:300]}
                  for name, passed, detail in scenario.check(outcome)]
    return {
        "name": scenario.name,
        "arguments": scenario.arguments,
        "input": scenario.input,
        "exit_code": outcome.meta.get("exit_code"),
        "result": report.get("result"),
        "error": report.get("error") or (outcome.stderr[:300] if report.get("result") is None else None),
        "exchanges": [{"service": exchange.get("service"), "title": (exchange.get("title") or "").strip(),
                       "answer": exchange.get("answer")} for exchange in report.get("exchanges") or []],
        "set_offset": report.get("set_offset"),
        "file_changed": report.get("file_changed"),
        "files": [path.split("/", 1)[0] + "/" + path.split("/")[-1] for path in outcome.meta.get("files") or []],
        "checks": checks,
    }


def scrub(value, roots: list[str]):
    """The value without the absolute folder the run used, so results name no local path."""
    if isinstance(value, dict):
        return {key: scrub(item, roots) for key, item in value.items()}
    if isinstance(value, list):
        return [scrub(item, roots) for item in value]
    if isinstance(value, str):
        for root in roots:
            value = value.replace(root, "KIT" + root[-2:] if root.endswith("\\\\") else "KIT" + root[-1])
    return value


def roots_of(root: str | None) -> list[str]:
    if not root:
        return []
    found = {root.rstrip("\\/")}
    if root.startswith("/"):
        found |= {str(Path(root).resolve()), root.removeprefix("/private")}
    separator = "\\" if "\\" in root else "/"
    roots = {item + separator for item in found if item}
    if separator == "\\":
        roots |= {item.replace("\\", "\\\\") for item in roots}
    return sorted(roots, key=len, reverse=True)


def reduce(out: Path, backend: str, commit: str | None) -> Path:
    environment = read_json(out / "environment.json")
    if environment is None:
        raise SystemExit(f"{out} has no environment.json")
    roots = roots_of(environment.pop("root", None))
    variants = manifest()["variants"]
    results = []
    for variant in variants:
        entry = {"id": variant["id"], "plugin": variant["plugin"]}
        if variant["support"] == "excluded":
            entry.update(status="excluded", note=EXCLUDED_NOTE, stages=[], scenarios=[])
            results.append(entry)
            continue
        cases = [scenario for scenario in SCENARIOS if scenario.variant == variant["id"]]
        if not cases:
            raise SystemExit(f"{variant['id']} has no scenario")
        outcomes = [(scenario, outcome_of(out, scenario, environment)) for scenario in cases]
        cause = CAUSES.get(variant["id"])
        stages, applied = stages_of(variant, outcomes, cause)
        entry.update(status=overall(stages), stages=stages,
                     scenarios=[scenario_summary(scenario, outcome) for scenario, outcome in outcomes])
        if entry["status"] in ("failed", "blocked") and backend in BACKENDS and "missing" not in BACKENDS[backend]:
            if applied:
                entry["cause"] = {"category": applied.category, "text": applied.text,
                                  "established": applied.established, "issues": applied.issues}
        if entry["status"] == "blocked" and "cause" not in entry:
            blocked = next(stage for stage in stages if stage["status"] == "blocked")
            if any(text in blocked["detail"] for text in NO_BACKEND):
                entry["cause"] = {"category": "backend", "text": BACKENDS.get(backend, {}).get(
                    "missing", ("", "this build has no HEM backend"))[1], "established": True, "issues": [516, 576]}
        results.append(entry)
    record = {
        "schema_version": 1,
        "purpose": "Results of the HEM corpus run on one backend (#586)",
        "reproduction": "scripts/hem_corpus_run.py",
        "source_commit": commit,
        "backend": {"id": backend, **{key: value for key, value in BACKENDS.get(backend, {}).items()
                                      if key in ("title", "description")}},
        "environment": environment,
        "manifest_sha256": corpus.sha256(corpus.MANIFEST.read_bytes()),
        "inputs": {name: {"description": INPUT_NOTES[name], "size": len(data), "sha256": corpus.sha256(data)}
                   for name, data in INPUTS.items()},
        "variants": results,
    }
    record = scrub(record, roots)
    RESULTS.mkdir(parents=True, exist_ok=True)
    path = RESULTS / f"{backend}.json"
    path.write_text(json.dumps(record, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    counts = {status: sum(1 for entry in results if entry["status"] == status)
              for status in (*STATUSES, "excluded")}
    print(f"{display_path(path)}: " + ", ".join(f"{count} {status}" for status, count in counts.items() if count))
    return path


def report(arguments: argparse.Namespace | None = None) -> str:
    variants = manifest()["variants"]
    records = {}
    for backend in BACKENDS:
        record = read_json(RESULTS / f"{backend}.json")
        if record:
            records[backend] = {entry["id"]: entry for entry in record["variants"]}
            records[backend]["_record"] = record
    lines = [
        "# HEM corpus results",
        "",
        "<!-- Generated by scripts/hem_corpus_run.py report from docs/evidence/hem/corpus-results/. -->",
        "",
        "Each supported variant of the [HEM corpus](hem-corpus.md) runs in hiewbie on generated inputs, and a",
        "check compares what the module did with values computed independently. A variant passes only when",
        "the result of every scenario is verified; a module that loads is not counted as working.",
        "",
        "The table uses per-variant corpus records. See the backend sections for focused replays",
        "that used a separate test set.",
        "",
        "| Status | Meaning |",
        "| --- | --- |",
        "| `passed` | The operation ran and its result was verified |",
        "| `failed` | The check ran and found wrong behavior |",
        "| `blocked` | A specific missing capability prevents the check |",
        "| `not_run` | No corpus result is recorded for this variant and backend |",
        "| `excluded` | Not supported: SECTOR needs raw disk access |",
        "",
    ]
    header = ["Variant", "Plugin", *(BACKENDS[backend]["title"] for backend in BACKENDS)]
    lines += ["| " + " | ".join(header) + " |", "| " + " | ".join("---" for _ in header) + " |"]
    for variant in variants:
        cells = [f"`{variant['id']}`", variant["plugin"]]
        for backend, settings in BACKENDS.items():
            entry = records.get(backend, {}).get(variant["id"])
            if entry:
                cells.append(f"`{entry['status']}`")
            elif variant["support"] == "excluded":
                cells.append("`excluded`")
            else:
                cells.append(f"`{settings.get('missing', ('not_run', ''))[0]}`")
        lines.append("| " + " | ".join(cells) + " |")
    lines.append("")
    included = {variant["id"] for variant in variants if variant["support"] != "excluded"}
    for backend, settings in BACKENDS.items():
        lines += [f"## {settings['title']}", ""]
        if focused := settings.get("focused"):
            lines += [focused, ""]
        record = records.get(backend, {}).get("_record")
        if not record:
            status, reason = settings.get("missing", ("not_run", "no results"))
            lines += [f"No run: `{status}`, {reason}.", ""]
            continue
        environment = record["environment"]
        execution = f" ({environment['execution']})" if environment.get("execution") else ""
        lines += [f"{settings['description']}. {environment.get('os')}{execution}; source commit "
                  f"`{(record.get('source_commit') or 'unknown')[:12]}`.", ""]
        capabilities = environment.get("capabilities", {})
        missing = [name.replace("_", " ") for name, value in capabilities.items() if not value]
        if missing:
            lines += ["Checks that this environment cannot observe stay `blocked`: " + ", ".join(missing) + ".", ""]
        supported = [entry for entry in record["variants"]
                     if entry["id"] in included and entry["status"] != "excluded"]
        passed = [entry for entry in supported if entry["status"] == "passed"]
        lines += [f"{len(passed)} of {len(included)} supported variants passed.", ""]
        unrecorded = included.difference(entry["id"] for entry in supported)
        if unrecorded:
            lines += [f"Variants missing from this run: {len(unrecorded)} (`not_run`).", ""]
        groups: dict[tuple, list[str]] = {}
        for entry in supported:
            if entry["status"] == "passed":
                continue
            stage = next(stage for stage in entry["stages"] if stage["status"] != "passed")
            cause = entry.get("cause")
            if cause:
                missing = [f"#{issue}" for issue in cause["issues"] if f"#{issue}" not in cause["text"]]
                kind = "" if cause["established"] else " (hypothesis)"
                cause_text = f"{cause['category']}{kind}: {cause['text']}" + (f" {', '.join(missing)}" if missing else "")
            else:
                cause_text = "not established"
            detail = stage["detail"].replace("|", "/").replace("\n", " ")[:220]
            key = (entry["status"], f"{stage['stage']}. {stage['name']}", detail, cause_text)
            groups.setdefault(key, []).append(entry["id"])
        if groups:
            lines += ["| Variants | Status | Stage | Diagnostics | Cause |", "| --- | --- | --- | --- | --- |"]
            for (status, stage, detail, cause_text), names in groups.items():
                listed = (f"all {len(names)} supported variants" if len(names) == len(included) and len(names) > 2
                          else ", ".join(f"`{name}`" for name in names))
                lines.append(f"| {listed} | `{status}` | {stage} | {detail} | {cause_text} |")
            lines.append("")
    text = "\n".join(lines).rstrip() + "\n"
    if arguments is None or not getattr(arguments, "check", False):
        REPORT.write_text(text, encoding="utf-8")
        print(f"wrote {display_path(REPORT)}")
    elif REPORT.read_text(encoding="utf-8") != text:
        raise SystemExit(f"{display_path(REPORT)} is out of date; run hem_corpus_run.py report")
    return text


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    build = commands.add_parser("kit", help="write the Windows kit")
    build.add_argument("--target", type=Path, required=True)
    build.add_argument("--output", type=Path, required=True)
    build.add_argument("--cache", type=Path, default=corpus.CACHE)
    container = commands.add_parser("windows", help="run the kit in a Hyper-V container and reduce it")
    container.add_argument("--context", required=True)
    container.add_argument("--target", type=Path, required=True)
    container.add_argument("--cache", type=Path, default=corpus.CACHE)
    container.add_argument("--commit")
    container.add_argument("--keep", type=Path, help="also keep the raw outputs in this folder")
    here = commands.add_parser("local", help="run the scenarios with this host's hiewbie and reduce them")
    here.add_argument("--hiewbie", type=Path, required=True)
    here.add_argument("--backend", required=True, choices=sorted(BACKENDS))
    here.add_argument("--cache", type=Path, default=corpus.CACHE)
    here.add_argument("--commit")
    fold = commands.add_parser("reduce", help="reduce the outputs of a run")
    fold.add_argument("--outputs", type=Path, required=True)
    fold.add_argument("--backend", required=True, choices=sorted(BACKENDS))
    fold.add_argument("--commit")
    write = commands.add_parser("report", help="write docs/hem-corpus-results.md")
    write.add_argument("--check", action="store_true", help="fail if the report is out of date")
    arguments = parser.parse_args()
    if arguments.command == "kit":
        print(kit(arguments.target, arguments.output, arguments.cache))
    elif arguments.command == "windows":
        windows(arguments)
    elif arguments.command == "local":
        local(arguments)
    elif arguments.command == "reduce":
        reduce(arguments.outputs, arguments.backend, arguments.commit)
    else:
        report(arguments)


if __name__ == "__main__":
    main()
