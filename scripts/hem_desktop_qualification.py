#!/usr/bin/env python3
"""Qualify original HEM modules from F11 on an interactive Windows desktop.

The headless records of hem_windows_reference.py show what a module reports
through the helper. This script shows the same modules in the editor itself:
F11, the consent dialog, the module's own dialogs and windows, the review and
the return to the document, on a Windows x64 desktop where someone is logged
on.

`kit` writes a folder with the editor and the helper from a Windows x64
package, the console driver, generated inputs, the modules from their checked
archives and one driver script per scenario. Copy the folder to `C:\\probe`
on the desktop and run

    powershell -NoProfile -ExecutionPolicy Bypass -File C:\\probe\\run.ps1

Each scenario gets a folder of its own, with only its modules in `Hem` and a
configuration folder of its own, so the consent dialog shows every time. The
editor runs in a console window of 80 by 25 cells; the driver sends it keys
as console input, reads the screen after the steps, photographs the console
and the module windows, and records frames whenever the picture changes. It
never moves the mouse or takes the focus. Copy `C:\\probe\\out` back and run
`reduce`: it checks each scenario against values that this script computes
from the inputs, and writes for each module a JSON result, a Markdown report,
PNG screenshots and a GIF screencast into
docs/evidence/hem/windows-qualification/<module>/.

The modules and their companion files are third-party files that the
repository does not redistribute; the kit takes them from the same checked
archives as hem_windows_reference.py. Screenshots show hiewbie and the
modules' own windows on the test desktop, nothing else of it.

`reduce` requires Pillow, for example Pillow==13.0.0.

    hem_desktop_qualification.py kit --package ZIP --archives DIR --output KIT [--only NAME ...]
    hem_desktop_qualification.py reduce --kit KIT --outputs OUT --commit SHA --evidence DIR [--only NAME ...]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import shutil
import struct
import sys
import zipfile
import zlib
from dataclasses import dataclass, field
from pathlib import Path

# python3 -I leaves the script's folder out of the path.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_windows_reference as reference  # noqa: E402

HERE = Path(__file__).resolve().parent
DRIVER = HERE / "hem_console_driver.cs"
RUNNER = HERE / "windows_hem_desktop_run.ps1"
# The run puts the kit here; reports name paths below it as they appear.
ROOT = "C:\\probe"
# The console window keeps HIEW's size.
COLUMNS, ROWS = 80, 25
# Frames of the screencast: the driver saves one whenever the picture changes;
# the GIF shortens pauses longer than this, in milliseconds.
FRAME_INTERVAL = 250
LONGEST_PAUSE = 1500


@dataclass
class Check:
    """An expectation on what a scenario left: `kind` is `screen` (the snap
    `where` shows `text`), `absent` (it does not), `log` (the driver's log
    has `text`), `controls` (the control dump `where` has `text`) or
    `unchanged` (the input file `where` keeps its bytes). With `any`, the
    snap shows one of the texts that `text` separates with `|`; with
    `header`, the first row of the snap has `text`; with `strip`, the photo
    `where` of EntropyAnalyzer's window has a gray strip whose 16 levels are
    the comma-separated `text`, within 2; with `near`, `text` is a label, a
    number and a tolerance separated by `|`, and the snap shows the label
    followed by a number within the tolerance."""
    kind: str
    where: str
    text: str = ""
    why: str = ""


@dataclass
class Scenario:
    name: str
    module: str
    evidence: str
    input: str
    arguments: list[str]
    steps: list[str]
    checks: list[Check]
    summary: str
    peers: tuple[str, ...] = ()
    companions: tuple[str, ...] = ()
    # Folders of an archive copied into the scenario: archive, prefix, folder.
    folders: tuple[tuple[str, str, str], ...] = ()
    # More generated files next to the input: input name, name in the folder.
    extra: tuple[tuple[str, str], ...] = ()
    # Runtime DLLs copied next to a program: DLL, folder in the scenario.
    app_local: tuple[tuple[str, str], ...] = ()
    # A C# source in inputs that the run compiles to the input on Windows.
    compile: str = ""
    # Single files of an archive: archive, member, path in the scenario.
    members: tuple[tuple[str, str, str], ...] = ()
    # A Python runtime that the run unpacks next to the editor: an MSI that
    # it unpacks with an administrative install, or an embeddable ZIP.
    python: str = ""
    # A device that the runner reads after the run, for a module that reads
    # one; the run needs an administrator.
    raw_read: str = ""
    # Screenshots that the report shows: file, caption.
    shots: list[tuple[str, str]] = field(default_factory=list)


# Modules that hem_windows_reference.py does not pin. The official Detect It
# Easy HEM archive answers with an empty body now; the Internet Archive kept
# the same bytes from 2015 to 2025 (SHA-1 WKFU7AOGMQXNUWUX4XXP2TDVXDDZZ7OP in
# its index), and the kit takes that copy.
EXTRA_ARCHIVES = {
    "DetectItEasy.zip": ("https://www.hiew.ru/files/DetectItEasy.zip",
                         "b075778526ec445774176d8c737e81a897d6dc7ddb1c152e6f871b3a8a68fd63",
                         "https://web.archive.org/web/20250415001224id_/https://hiew.ru/files/DetectItEasy.zip"),
    # dosprog's download card serves this RAR; the private mirror keeps a copy.
    "HEM_sector.ver.0.000a.English.rar": (reference.DOSPROG["SECTOR"][0], reference.DOSPROG["SECTOR"][1],
                                          reference.DOSPROG["SECTOR"][0]),
}
EXTRA_MODULES = {
    "DIE": ("DetectItEasy.zip", "DIE_Hem/DIE_Hem.hem", "DIE_Hem.hem"),
    "SECTOR": ("HEM_sector.ver.0.000a.English.rar", "SECTOR.HEM", "SECTOR.hem"),
    "pyhiew-python25": ("pyhiew030.zip", "python25/pyhiew.hem", "pyhiew.hem"),
    "pyhiew-0.5.1": ("pyhiew-v0.5.1.zip", "pyhiew.hem", "pyhiew.hem"),
}


def module_entry(name: str) -> tuple[str, str, str]:
    """Archive, member and file name of a module."""
    if name in EXTRA_MODULES:
        return EXTRA_MODULES[name]
    archive, member, path = reference.MODULES[name]
    return archive, member, Path(path).name


def archive_info(archive: str) -> tuple[str, str, str]:
    """URL, SHA-256 and the URL the kit took it from."""
    if archive in EXTRA_ARCHIVES:
        return EXTRA_ARCHIVES[archive]
    url, expected = reference.ARCHIVES[archive]
    return url, expected, url


def archive_bytes(archives: Path, archive: str, member: str) -> bytes:
    if archive not in EXTRA_ARCHIVES:
        return reference.extract(archives, archive, member)
    data = (archives / archive).read_bytes()
    if sha256(data) != EXTRA_ARCHIVES[archive][1]:
        raise SystemExit(f"{archive} does not match its pinned SHA-256")
    if archive.endswith(".rar"):
        # dosprog's archives are RAR 2.0, which neither Python nor every
        # 7-Zip build reads; arcforge-cli does, as hem_corpus.py uses it.
        import subprocess
        import tempfile
        tool = os.environ.get("HIEWBIE_ARCFORGE") or shutil.which("arcforge-cli")
        if not tool:
            raise SystemExit(f"arcforge-cli is needed for {archive}; set HIEWBIE_ARCFORGE")
        with tempfile.TemporaryDirectory() as work:
            target = Path(work) / "out"
            subprocess.run([tool, "extract", str(archives / archive), "--output", str(target), "--json"],
                           check=True, capture_output=True)
            return (target / member).read_bytes()
    with zipfile.ZipFile(archives / archive) as bundle:
        return bundle.read(member)


def archive_folder(archives: Path, archive: str, prefix: str, target: Path) -> None:
    data = (archives / archive).read_bytes()
    if sha256(data) != archive_info(archive)[1]:
        raise SystemExit(f"{archive} does not match its pinned SHA-256")
    with zipfile.ZipFile(archives / archive) as bundle:
        for member in bundle.namelist():
            if member.startswith(prefix) and not member.endswith("/"):
                path = target / member[len(prefix):]
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(bundle.read(member))


# Runtime DLLs that the kit takes out of a pinned installer and puts next to
# the program that needs them, because the test account cannot install
# anything: DLL, (installer, member of its vc_red.cab, SHA-256).
RUNTIME_DLLS = {
    "MSVCR100.dll": ("vcredist_x86.exe", "F_CENTRAL_msvcr100_x86",
                     "60c06e0fa4449314da3a0a87c1a9d9577df99226f943637e06f61188e5862efa"),
    "MSVCP100.dll": ("vcredist_x86.exe", "F_CENTRAL_msvcp100_x86",
                     "d769fafa2b3232de9fa7153212ba287f68e745257f1c00fafb511e7a02de7adf"),
}


def runtime_dll(archives: Path, work: Path, name: str) -> bytes:
    """A DLL from a pinned runtime installer, unpacked with 7-Zip."""
    import os
    import subprocess
    installer, member, expected = RUNTIME_DLLS[name]
    if sha256((archives / installer).read_bytes()) != reference.RUNTIMES[installer][1]:
        raise SystemExit(f"{installer} does not match its pinned SHA-256")
    seven = os.environ.get("HIEWBIE_7ZIP") or shutil.which("7zz") or shutil.which("7z")
    if not seven:
        raise SystemExit("7-Zip (7zz or 7z) is needed to unpack the runtime; set HIEWBIE_7ZIP")
    outer, inner = work / installer, work / f"{installer}.cab"
    if not (outer / "vc_red.cab").exists():
        subprocess.run([seven, "x", "-y", f"-o{outer}", str(archives / installer)], check=True,
                       stdout=subprocess.DEVNULL)
    if not (inner / member).exists():
        subprocess.run([seven, "x", "-y", f"-o{inner}", str(outer / "vc_red.cab"), member], check=True,
                       stdout=subprocess.DEVNULL)
    data = (inner / member).read_bytes()
    if sha256(data) != expected:
        raise SystemExit(f"{name} from {installer} does not match its pinned SHA-256")
    return data


# Generated inputs: name, bytes. Reports name the generator.
def pe_with_entry(code: bytes) -> bytes:
    """pe.exe with other bytes at its entry point, file offset 400."""
    data = bytearray(reference.pe_input())
    data[0x400:0x400 + len(code)] = code
    return bytes(data)


def signature_bytes(pattern: str) -> bytes:
    """The bytes of a PE Sniffer pattern, with 00 for each `::` wildcard."""
    return bytes(0 if pattern[i:i + 2] == "::" else int(pattern[i:i + 2], 16) for i in range(0, len(pattern), 2))


def sniffer_signatures(archives: Path) -> list[tuple[str, str]]:
    """The signatures of PE Sniffer's Signs.txt, as its notes describe them:
    a name and hexadecimal bytes at the entry point, `::` for any byte."""
    text = reference.extract(archives, "PESniffer102.zip", "Signs.txt").decode("latin-1")
    body = text.split("<<BEGIN>>", 1)[1].split("<<END>>", 1)[0]
    return re.findall(r"^\[(.*)=([0-9A-F:]+)\]", body, re.M)


def sniffer_matches(signatures: list[tuple[str, str]], code: bytes) -> list[str]:
    """The names whose pattern matches the bytes at the entry point."""
    found = []
    for name, pattern in signatures:
        tokens = [pattern[i:i + 2] for i in range(0, len(pattern), 2)]
        if len(tokens) <= len(code) and all(t == "::" or int(t, 16) == code[i] for i, t in enumerate(tokens)):
            found.append(name)
    return found


def pe_checksum(data: bytes) -> int:
    """The PE CheckSum: 16-bit one's-complement sum of the file without the
    field itself, plus the file size."""
    field = int.from_bytes(data[0x3C:0x40], "little") + 24 + 64
    total = 0
    padded = data + bytes(len(data) % 2)
    for offset in range(0, len(padded), 2):
        if offset in (field, field + 2):
            continue
        total += padded[offset] | padded[offset + 1] << 8
        total = (total & 0xFFFF) + (total >> 16)
    return ((total & 0xFFFF) + (total >> 16)) + len(data)


def with_field(data: bytes, offset: int, value: int, size: int = 4) -> bytes:
    changed = bytearray(data)
    changed[offset:offset + size] = value.to_bytes(size, "little")
    return bytes(changed)


PE_HEADER = 0x80
OPTIONAL = PE_HEADER + 24
SECTIONS = OPTIONAL + 0xE0


def pe_checksum_set() -> bytes:
    """pe.exe with its correct CheckSum."""
    pe = reference.pe_input()
    return with_field(pe, OPTIONAL + 64, pe_checksum(pe))


def pe_bad_section() -> bytes:
    """pe.exe whose last section, .reloc, claims 400 bytes of raw data where
    the file has 200: the section runs past the end of the file."""
    return with_field(reference.pe_input(), SECTIONS + 3 * 40 + 16, 0x400)


def ver_node(key: str, value: bytes, value_length: int, text: bool, children: list[bytes]) -> bytes:
    """One VS_VERSIONINFO node with its children, each on a 4-byte boundary."""
    name = (key + "\0").encode("utf-16-le")
    out = bytearray(struct.pack("<HHH", 0, value_length, 1 if text else 0) + name)
    out += bytes(-len(out) % 4) + value
    for child in children:
        out += bytes(-len(out) % 4) + child
    struct.pack_into("<H", out, 0, len(out))
    return bytes(out)


VERSION_STRINGS = (
    ("CompanyName", "hiewbie test fixture"),
    ("FileDescription", "VerInfoX qualification input"),
    ("FileVersion", "1.2.3.4"),
    ("InternalName", "version-probe"),
    ("OriginalFilename", "version.exe"),
    ("ProductName", "hiewbie"),
    ("ProductVersion", "5.6.7.8"),
)
VERSION_FILE = (1, 2, 3, 4)
VERSION_PRODUCT = (5, 6, 7, 8)


def version_info() -> bytes:
    fixed = struct.pack("<13I", 0xFEEF04BD, 0x00010000,
                        VERSION_FILE[0] << 16 | VERSION_FILE[1], VERSION_FILE[2] << 16 | VERSION_FILE[3],
                        VERSION_PRODUCT[0] << 16 | VERSION_PRODUCT[1], VERSION_PRODUCT[2] << 16 | VERSION_PRODUCT[3],
                        0x3F, 0, 0x40004, 1, 0, 0, 0)
    strings = [ver_node(key, (text + "\0").encode("utf-16-le"), len(text) + 1, True, [])
               for key, text in VERSION_STRINGS]
    table = ver_node("040904B0", b"", 0, True, strings)
    string_info = ver_node("StringFileInfo", b"", 0, True, [table])
    translation = ver_node("Translation", struct.pack("<HH", 0x409, 1200), 4, False, [])
    var_info = ver_node("VarFileInfo", b"", 0, True, [translation])
    return ver_node("VS_VERSION_INFO", fixed, len(fixed), False, [string_info, var_info])


RSRC_RVA = 0x5000
VERSION_DATA = 0x60  # offset of the version data in .rsrc


def version_input() -> bytes:
    """pe.exe with a fifth section, .rsrc, that holds one RT_VERSION resource
    (ID 1, language 409) with the fields above."""
    pe = bytearray(reference.pe_input())
    info = version_info()
    rsrc = bytearray(VERSION_DATA)

    def directory(at: int, ident: int, target: int, subdirectory: bool) -> None:
        struct.pack_into("<IIHHHH", rsrc, at, 0, 0, 0, 0, 0, 1)
        struct.pack_into("<II", rsrc, at + 16, ident, target | (0x80000000 if subdirectory else 0))

    directory(0x00, 16, 0x18, True)
    directory(0x18, 1, 0x30, True)
    directory(0x30, 0x409, 0x48, False)
    struct.pack_into("<IIII", rsrc, 0x48, RSRC_RVA + VERSION_DATA, len(info), 0, 0)
    rsrc += info
    raw = bytes(rsrc) + bytes(-len(rsrc) % 0x200)
    offset = len(pe)
    struct.pack_into("<H", pe, PE_HEADER + 6, 5)
    struct.pack_into("<I", pe, OPTIONAL + 56, RSRC_RVA + 0x1000)
    struct.pack_into("<II", pe, OPTIONAL + 96 + 2 * 8, RSRC_RVA, len(rsrc))
    struct.pack_into("<8sIIIIIIHHI", pe, SECTIONS + 4 * 40, b".rsrc", len(rsrc), RSRC_RVA, len(raw), offset,
                     0, 0, 0, 0, 0x40000040)
    return bytes(pe) + raw


def where_long_input() -> bytes:
    """pe.exe whose .text tail holds 64 calls to the function at 401300,
    file offset 700, so that WhereComesFrom lists many references."""
    pe = bytearray(reference.pe_input())
    target = 0x1300
    pe[0x700:0x703] = b"\x33\xC0\xC3"  # xor eax,eax; ret
    for index in range(64):
        at = 0x1180 + 5 * index
        pe[0x400 + at - 0x1000:0x400 + at - 0x1000 + 5] = b"\xE8" + (target - (at + 5)).to_bytes(4, "little",
                                                                                                 signed=True)
    return bytes(pe)


def map_input() -> bytes:
    """64 KiB in four 16 KiB regions: zeros, FF bytes, a SHA-256 stream and text."""
    region = 0x4000
    stream, block = b"", b"hiewbie map"
    while len(stream) < region:
        block = hashlib.sha256(block).digest()
        stream += block
    text = (b"hiewbie MapAndJump text region\r\n" * region)[:region]
    return bytes(region) + b"\xFF" * region + stream[:region] + text


def png_input() -> bytes:
    """A 2 by 2 pixel RGB PNG."""
    def chunk(kind: bytes, body: bytes) -> bytes:
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    pixels = b"".join(b"\0" + bytes([0x20, 0x40, 0x80] * 2) for _ in range(2))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(pixels, 9)) + chunk(b"IEND", b""))


# The functions and data of pe.exe that the map files name: segment,
# offset, name, address. Segments count the sections of pe.exe from 1.
MAP_SYMBOLS = (
    (1, 0x000, "_hiewbie_entry", 0x401000),
    (1, 0x040, "_hiewbie_count_down", 0x401040),
    (1, 0x100, "_hiewbie_call_loop", 0x401100),
    (3, 0x000, "_hiewbie_module_handle", 0x403000),
    (3, 0x004, "_hiewbie_loop_count", 0x403004),
    (3, 0x008, "_hiewbie_code_pointers", 0x403008),
)


def msvc_map() -> bytes:
    """A map file in the layout of the Microsoft linker for pe.exe."""
    lines = [
        " pe", "",
        " Timestamp is 5f5e1000 (Sun Sep 13 12:26:40 2020)", "",
        " Preferred load address is 00400000", "",
        " Start         Length     Name                   Class",
        " 0001:00000000 00000300H .text                   CODE",
        " 0002:00000000 0000007dH .rdata                  DATA",
        " 0003:00000000 00000030H .data                   DATA", "",
        "  Address         Publics by Value              Rva+Base       Lib:Object", "",
        " 0000:00000000       ___ImageBase               00400000     <linker-defined>",
    ]
    for segment, offset, name, address in MAP_SYMBOLS:
        kind = "f" if segment == 1 else " "
        lines.append(f" {segment:04X}:{offset:08X}       {name:<26} {address:08X} {kind}   pe.obj")
    lines += ["", " entry point at        0001:00000000", "", " Static symbols", ""]
    return ("\r\n".join(lines) + "\r\n").encode("ascii")


def garbage_map() -> bytes:
    """Text that is no map file of any linker."""
    return b"hiewbie: this is not a map file\r\n" * 4


# Decorated names for MSVC Demangler, each at a multiple of 40h.
DECORATED_NAMES = (
    "?probe@@YAHH@Z",
    "??0Widget@hiewbie@@QAE@XZ",
    "?Get@Widget@hiewbie@@QBEHXZ",
    "?Sum@hiewbie@@YGHHH@Z",
)


def undecorate_input() -> bytes:
    data = bytearray(0x40 * len(DECORATED_NAMES))
    for index, name in enumerate(DECORATED_NAMES):
        data[0x40 * index:0x40 * index + len(name)] = name.encode("ascii")
    return bytes(data)


# The DSymLoad input: a small program and its PDB, built with clang and
# lld-link. One function has a name longer than the 160 bytes that hiewbie
# accepts for a name.
LONG_NAME = "hiewbie_name_longer_than_the_editor_accepts_" + "x" * 140
SYMBOL_SOURCE = f"""/* A small program for DSymLoad: its PDB names these functions and data. */
int hiewbie_counter = 7;
const char hiewbie_label[] = "hiewbie DSymLoad fixture";
static int __cdecl add_one(int value) {{ return value + 1; }}
int __cdecl hiewbie_square(int value) {{ return value * value; }}
int __stdcall hiewbie_sum(int a, int b) {{ return add_one(a) + b; }}
int __cdecl {LONG_NAME}(void) {{ return 0; }}
void __cdecl hiewbie_start(void) {{ hiewbie_counter = hiewbie_square(hiewbie_sum(2, 3)) + {LONG_NAME}(); }}
"""


def symbol_inputs(work: Path) -> dict[str, bytes]:
    """symbols.exe, symbols.pdb and symbols.json, the symbols that
    llvm-pdbutil reads from the PDB with their addresses. The paths in the
    PDB name C:\\probe, not the folder of the build."""
    import os
    import subprocess

    def tool(variable: str, name: str) -> str:
        found = os.environ.get(variable) or shutil.which(name)
        if not found:
            raise SystemExit(f"{name} is needed for the DSymLoad input; set {variable}")
        return found

    clang, linker, pdbutil = (tool("HIEWBIE_CLANG", "clang"), tool("HIEWBIE_LLD_LINK", "lld-link"),
                              tool("HIEWBIE_LLVM_PDBUTIL", "llvm-pdbutil"))
    work.mkdir(parents=True, exist_ok=True)
    (work / "symbols.c").write_text(SYMBOL_SOURCE)
    subprocess.run([clang, "--target=i686-pc-windows-msvc", "-O0", "-g", "-gcodeview", "-gno-codeview-command-line",
                    "-fno-stack-protector", "-ffreestanding", "-fno-builtin", "-fdebug-compilation-dir=.",
                    "-fcoverage-compilation-dir=.", "-c", "symbols.c", "-o", "symbols.obj"], cwd=work, check=True)
    subprocess.run([linker, "/entry:hiewbie_start", "/subsystem:console", "/nodefaultlib", "/debug",
                    "/pdb:symbols.pdb", "/pdbaltpath:symbols.pdb", "/pdbsourcepath:C:\\probe", "/Brepro",
                    "/out:symbols.exe", "/base:0x400000", "/dynamicbase:no", "symbols.obj"], cwd=work, check=True)
    dump = subprocess.run([pdbutil, "dump", "-symbols", "-globals", "symbols.pdb"], cwd=work, check=True,
                          capture_output=True, text=True).stdout
    exe = (work / "symbols.exe").read_bytes()
    header = int.from_bytes(exe[0x3C:0x40], "little")
    count = int.from_bytes(exe[header + 6:header + 8], "little")
    table = header + 24 + int.from_bytes(exe[header + 20:header + 22], "little")
    sections = [int.from_bytes(exe[table + 40 * i + 12:table + 40 * i + 16], "little") for i in range(count)]
    symbols = {}
    for kind, name, segment, offset in re.findall(
            r"(S_GPROC32|S_LPROC32|S_GDATA32|S_LDATA32) \[size = \d+\] `([^`]+)`\n.*?addr = (\d{4}):(\d{4})",
            dump, re.S):
        symbols[name] = {"kind": kind, "address": f"{0x400000 + sections[int(segment) - 1] + int(offset):08X}"}
    manifest = {"tools": {name: Path(path).name for name, path in
                          (("clang", clang), ("lld-link", linker), ("llvm-pdbutil", pdbutil))},
                "source": SYMBOL_SOURCE, "symbols": symbols}
    return {"symbols.exe": exe, "symbols.pdb": (work / "symbols.pdb").read_bytes(),
            "symbols.json": json.dumps(manifest, indent=1).encode()}


ENTROPY_BLOCK = 0x100


def entropy_input() -> bytes:
    """4 KiB in 256-byte blocks: four of zeros, four of text, four byte
    ramps and four of a SHA-256 stream."""
    stream, block = b"", b"hiewbie entropy"
    while len(stream) < 4 * ENTROPY_BLOCK:
        block = hashlib.sha256(block).digest()
        stream += block
    return (bytes(4 * ENTROPY_BLOCK) + (b"hiewbie " * (4 * ENTROPY_BLOCK // 8))
            + bytes(range(256)) * 4 + stream[:4 * ENTROPY_BLOCK])


# A managed program with known P/Invoke entries for PInvoker. It declares
# them and never calls them.
PINVOKE_SOURCE = r"""using System;
using System.Runtime.InteropServices;

static class Native
{
    [DllImport("kernel32.dll")]
    public static extern uint GetTickCount();

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr GetModuleHandleW(string name);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int MessageBoxW(IntPtr owner, string text, string caption, uint type);

    [DllImport("hiewbie_probe.dll", EntryPoint = "probe_entry", CallingConvention = CallingConvention.Cdecl)]
    public static extern int Probe(int value);
}

static class Program
{
    static int Main()
    {
        return 0;
    }
}
"""
PINVOKE_ENTRIES = ("GetTickCount", "GetModuleHandleW", "MessageBoxW", "probe_entry")

# The one script that the PyHiew runs execute. pyhiew's own runtime files
# (hiew.py, init.py and the script browser) come from its archive; none of
# its sample scripts are copied. It runs on Python 2.5, 2.7 and 3.
PYHIEW_SCRIPT = """# Written for hiewbie's qualification: reads 16 bytes at offset 20h,
# shows them and their sum, and moves the cursor to offset 40h.
import hiew

rc, data = hiew.FileRead(0x20, 16)
if data is None:
    hiew.Message("hiewbie probe", "read failed: %d" % rc)
else:
    values = [ord(c) if isinstance(c, str) else c for c in data]
    text = " ".join(["%02X" % v for v in values])
    hiew.Message("hiewbie probe", "%s sum %d" % (text, sum(values)))
    hiew.ReturnOffset(0x40)
"""


def entropy(data: bytes) -> float:
    counts = [0] * 256
    for byte in data:
        counts[byte] += 1
    return -sum(count / len(data) * math.log2(count / len(data)) for count in counts if count)


SNIFFER_SAMPLES = {
    # file: the signature whose bytes stand at the entry point.
    "sniff-vb.exe": "Microsoft Visual Basic v5.0 - v6.0",
    "sniff-msvc-dll.exe": "Microsoft Visual C++ 6.0 DLL",
}


def inputs(archives: Path) -> dict[str, bytes]:
    pe = reference.pe_input()
    files = {
        "pe.exe": pe,
        "data.bin": bytes(range(256)),
        "pe-checksum.exe": pe_checksum_set(),
        "pe-bad-section.exe": pe_bad_section(),
        "version.exe": version_input(),
        "where-long.exe": where_long_input(),
        "map.bin": map_input(),
        "files.zip": reference.zip_input(),
        "image.png": png_input(),
        "text.txt": b"hiewbie plain text fixture\r\n" * 16,
        "pe.map": msvc_map(),
        "garbage.map": garbage_map(),
        "undec.bin": undecorate_input(),
        "entropy.bin": entropy_input(),
        "pinvoke.cs": PINVOKE_SOURCE.encode(),
        "hiewbie_probe.py": PYHIEW_SCRIPT.replace("\n", "\r\n").encode(),
    }
    signatures = dict(sniffer_signatures(archives))
    for name, signature in SNIFFER_SAMPLES.items():
        files[name] = pe_with_entry(signature_bytes(signatures[signature]))
    return files


INPUT_NOTES = {
    "pe.exe": "hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations",
    "data.bin": "bytes 00 to FF",
    "pe-checksum.exe": "pe.exe with its correct CheckSum in the optional header",
    "pe-bad-section.exe": "pe.exe whose .reloc section claims 400h bytes of raw data where the file has 200h",
    "version.exe": "pe.exe with a .rsrc section holding one RT_VERSION resource with known fields",
    "where-long.exe": "pe.exe with 64 more calls to a function at 401300",
    "map.bin": "64 KiB: 16 KiB of zeros, of FF bytes, of a SHA-256 stream and of text",
    "files.zip": "hem_windows_reference.zip_input(): a ZIP with a stored and a deflated file",
    "image.png": "a 2 by 2 pixel RGB PNG",
    "text.txt": "16 lines of ASCII text",
    "pe.map": "a map file for pe.exe in the layout of the Microsoft linker, with six public symbols",
    "garbage.map": "four lines of text that are no map file",
    "undec.bin": "four MSVC decorated names, each at a multiple of 40h",
    "entropy.bin": "4 KiB in 256-byte blocks: four of zeros, four of text, four byte ramps, four of a SHA-256 stream",
    "pinvoke.exe": "an x86 .NET program that the run compiles from pinvoke.cs with four P/Invoke declarations",
    "symbols.exe": "a small i686 program built with clang and lld-link from the source in symbols.json",
    "symbols.pdb": "the PDB of symbols.exe",
    "pinvoke.cs": "the C# source of pinvoke.exe",
    "hiewbie_probe.py": "a PyHiew script written for the qualification",
    "sniff-vb.exe": "pe.exe with the bytes of the PE Sniffer signature \"Microsoft Visual Basic v5.0 - v6.0\" "
                    "at its entry point, 00 for each wildcard",
    "sniff-msvc-dll.exe": "pe.exe with the bytes of the PE Sniffer signature \"Microsoft Visual C++ 6.0 DLL\" "
                          "at its entry point, 00 for each wildcard",
}


# Driver steps shared by the scenarios.
def begin(file: str) -> list[str]:
    # The title row shows the first 17 characters of the name.
    return [f"wait 30 {file[:12]}", "place 400 160", f"record {FRAME_INTERVAL}", "sleep 500", "shot 00-editor.png"]


def open_module(row: int, label: str) -> list[str]:
    """F11, the HEM row (after the two built-in extensions) and the consent
    dialog of a module that has no saved grant."""
    # The catalog keeps its last row and has no Home key: Up goes to the top.
    return ["keys F11", "wait 10 Extensions", "sleep 300", f"keys Up*12 Down*{row + 2} Enter",
            f"wait 15 Run the HEM module {label}"]


def state(tag: str) -> list[str]:
    """The editor's console modes, the helpers left and the focused window."""
    return [f"modes {tag}", f"helpers {tag}", f"focus {tag}"]


def close_review(title: str, tag: str) -> list[str]:
    """Escape closes the review; the catalog stays open with the outcome,
    and a second Escape closes it."""
    return ["keys Esc", f"gone 10 {title}", "sleep 400", f"snap {tag}-catalog", "keys Esc",
            "gone 10 Extensions", "sleep 400", f"snap {tag}-editor"]


FINISH = ["finally", "stop", "?keys Esc", "?keys Esc", "?keys F10", "?exit 10"]


def sniffer_session(file: str) -> list[str]:
    hem = "PESniffer.hem"
    return begin(file) + open_module(0, hem) + [
        "sleep 400", "snap 01-consent", "shot 01-consent.png",
        # Escape in the consent dialog cancels: the module does not run.
        "keys Esc", "sleep 800", "snap 02-canceled", *state("canceled"),
    ] + open_module(0, hem) + [
        "keys F5", "wait 20 Total signatures in database", "sleep 600", "snap 03-result", "shot 03-result.png",
        *state("result"),
        "keys Esc", "wait 10 PE Sniffer: Completed", "sleep 400", "snap 04-review", "shot 04-review.png",
        *close_review("PE Sniffer: Completed", "05"), *state("closed"),
    ] + open_module(0, hem) + [
        # A second run in the same session needs the same consent.
        "keys F5", "wait 20 Total signatures in database", "sleep 400", "snap 06-again", "shot 06-again.png",
        "keys Esc", "wait 10 PE Sniffer: Completed", *close_review("PE Sniffer: Completed", "07"),
        *state("end"), "keys Down", "sleep 400", "snap 08-down",
    ] + FINISH


def sniffer_not_pe(file: str) -> list[str]:
    """A file that is not a PE program: the module's file kinds leave it out."""
    hem = "PESniffer.hem"
    return begin(file) + open_module(0, hem) + [
        "sleep 400", "snap 01-consent",
        "keys F5", "wait 15 does not support", "sleep 400", "snap 03-refused", "shot 03-refused.png",
        *state("refused"), "keys Esc", "sleep 600", "snap 04-editor",
    ] + FINISH


def sniffer_checks(file: str, names: list[str]) -> list[Check]:
    checks = [
        Check("screen", "01-consent", "SHA-256", "the consent dialog names the module and its hash"),
        Check("absent", "02-canceled", "Run the HEM module", "Escape in the consent dialog cancels"),
        Check("log", "", "helpers canceled: 0", "no helper runs after the cancel"),
        Check("screen", "04-review", "PE Sniffer: Completed", "the review shows the module's end"),
        Check("screen", "05-catalog", "PE Sniffer: the document is unchanged",
              "closing the review returns to the catalog, which notes the outcome"),
        Check("absent", "05-editor", "Extensions", "Escape closes the catalog"),
        Check("log", "", "helpers closed: 0", "the helper ends with the module"),
        Check("screen", "08-down", "", "keys move the cursor after the module"),
        Check("unchanged", file, why="the module leaves the file as it was"),
    ]
    for snap in ("03-result", "06-again"):
        checks.append(Check("screen", snap, "Total signatures in database: 638",
                            "PE Sniffer reads all 638 signatures of Signs.txt"))
        if names:
            checks.append(Check("any", snap, "|".join(names),
                                "the verdict is a signature whose bytes stand at the entry point"))
        else:
            checks.append(Check("screen", snap, "Unknown", "no signature matches at the entry point"))
            checks.append(Check("screen", snap, "Matches found: 0", "no signature matches anywhere"))
    return checks


def not_pe_checks(file: str) -> list[Check]:
    return [
        Check("screen", "01-consent", "SHA-256", "the consent dialog names the module and its hash"),
        Check("screen", "03-refused", "PESniffer.hem: the module does not support this kind of f",
              "the module's file kinds exclude a file that is not PE, so it does not run"),
        Check("log", "", "helpers refused: 0", "no helper is left"),
        Check("unchanged", file, why="the file stays as it was"),
    ]

# The plans of the qualification. Each module runs from F11: the consent
# dialog first (Escape cancels it), then a run whose result the checks
# compare with values computed here from the generated inputs, the review
# after the module, and for the main scenario of a module a second run in
# the same session.

def flow(file: str, hem: str, name: str, run: list[str], leave: list[str], *, row: int = 0,
         outcome: str = "Completed", again: list[str] | None = None, leave_again: list[str] | None = None,
         outcome_again: str = "Completed", between: list[str] = (), keep: bool = False,
         after: list[str] = (), quiet: bool = False, quiet_again: bool = False) -> list[str]:
    """The steps of a session. `run` follows F5 and ends with the module's
    result on the screen; `leave` returns from the module to the review.
    A quiet run leaves nothing to review: hiewbie closes the catalog and
    notes the outcome in the editor's status line."""
    review = f"{name}: completed; the document is unchanged" if quiet else f"{name}: {outcome}"
    steps = begin(file) + open_module(row, hem) + [
        "sleep 400", "snap 01-consent", "shot 01-consent.png",
        "keys Esc", "sleep 800", "snap 02-canceled", *state("canceled"),
    ] + open_module(row, hem) + ["keys F5", *run, *state("result"), *leave,
                                 f"wait 60 {review}", "sleep 400", "snap 04-review", "shot 04-review.png"]
    if keep:
        steps += ["keys F4", "sleep 400", "snap 04-kept"]
    steps += ([] if quiet else close_review(review, "05")) + state("closed")
    if again is not None:
        second = (f"{name}: completed; the document is unchanged" if quiet_again
                  else f"{name}: {outcome_again}")
        steps += [*between] + open_module(row, hem) + [
            "keys F5", *again, *(leave_again if leave_again is not None else leave),
            f"wait 60 {second}", "sleep 300", "snap 06-review"] + (
            [] if quiet_again else close_review(second, "07")) + state("end")
    return steps + ["keys Down", "sleep 400", "snap 08-down", *after] + FINISH


CATALOG_WIDTH = 58  # characters of the outcome that the F11 catalog shows


def quiet_checks(name: str, tag: str, why: str) -> list[Check]:
    notice = f"{name}: completed; the document is unchanged"
    return [Check("screen", tag, notice, why),
            Check("absent", tag, "Extensions", "with nothing to review, the catalog closes")]


def flow_checks(file: str, name: str, *, outcome: str = "Completed", again: bool = False,
                outcome_again: str = "Completed", kept: bool = False, quiet: bool = False,
                quiet_again: bool = False) -> list[Check]:
    """What every session shows: consent, cancel, review, catalog, the
    helper's end, keys after the module and the file's bytes."""
    message = "its results kept" if kept else "the document is unchanged"
    checks = [
        Check("screen", "01-consent", "SHA-256", "the consent dialog names the module and its hash"),
        Check("absent", "02-canceled", "Run the HEM module", "Escape in the consent dialog cancels"),
        Check("log", "", "helpers canceled: 0", "no helper runs after the cancel"),
    ]
    if quiet:
        checks += quiet_checks(name, "04-review", "the module ends without results, and the status line says so")
    else:
        checks += [
            Check("screen", "04-review", f"{name}: {outcome}", "the review shows how the module ended"),
            Check("screen", "05-catalog", f"{name}: {message}"[:CATALOG_WIDTH],
                  "closing the review returns to the catalog, which notes the outcome"),
            Check("absent", "05-editor", "Extensions", "Escape closes the catalog"),
        ]
    checks += [
        Check("log", "", "helpers closed: 0", "the helper ends with the module"),
        Check("unchanged", file, why="the module leaves the file as it was"),
    ]
    if again:
        if quiet_again:
            checks += quiet_checks(name, "06-review", "a second run in the same session ends without results")
        else:
            checks += [
                Check("screen", "06-review", f"{name}: {outcome_again}", "a second run in the same session ends"),
                Check("screen", "07-catalog", f"{name}: the document is unchanged"[:CATALOG_WIDTH],
                      "the catalog notes the second outcome"),
            ]
        checks.append(Check("log", "", "helpers end: 0", "the helper of the second run ends too"))
    return checks


def result_shots(*extra: tuple[str, str], quiet: bool = False) -> list[tuple[str, str]]:
    last = ("04-review.png", "The editor after the module returns, with the outcome in the status line"
            if quiet else "The review after the module returns")
    return [("01-consent.png", "F11 asks for consent before the module runs"), *extra, last]


# WhereComesFrom on pe.exe: the references that pe_input() builds, as
# "target <- source: instruction" rows. The module decodes at every offset,
# so its list also has two rows that start inside other instructions.
WHERE_ROWS = (
    "00401040 <- 00401015: call", "00401040 <- 0040110E: call", "00401100 <- 00401010: call",
    "00402000 <- 0040101C: call", "00402004 <- 00401005: call", "0040300C <- 00401108: call",
    "00403000 <- 0040100B: mov", "00403004 <- 00401040: mov",
    "0040104A <- 0040104B: jnz", "0040104D <- 00401048: jz",
    "00401100 <- 00403008: dw", "00401040 <- 0040300C: dw",
)
WHERE_EXTRA = ("00401013 <- 00401011: jmps", "00403000 <- 0040100A: add")


def where_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "WhereComesFrom 2.02", "WhereComesFrom.hem"
    pe = files["pe.exe"]
    # The third row, the call at 40110E, is where Enter goes.
    call = pe[0x50E:0x513].hex().upper()
    menu = "Total references: 14"
    steps = flow("pe.exe", hem, name,
                 [f"wait 20 {menu}", "sleep 400", "snap 03-result", "shot 03-result.png"], ["keys Down Down Enter"],
                 again=[f"wait 20 {menu}", "sleep 300", "snap 06-again"], leave_again=["keys Esc"])
    checks = flow_checks("pe.exe", name, again=True) + [
        Check("screen", "03-result", menu, "the module counts the references of pe.exe"),
        *[Check("screen", "03-result", row, "pe_input() builds this reference") for row in WHERE_ROWS],
        Check("header", "05-editor", ".0040110E", "Enter on the third row goes to its source, the call at 40110E"),
        Check("screen", "05-editor", f".0040110E: {call}", "the cursor stands on the call to 401040"),
        Check("screen", "06-again", menu, "the second run lists the same references"),
        Check("header", "07-editor", ".0040110E", "Escape in the list leaves the cursor where it was"),
    ]
    long_menu = "Total references: 85"
    long_steps = (begin("where-long.exe") + open_module(0, hem)
                  + ["keys F5", f"wait 20 {long_menu}", "sleep 300", "snap 03-result", "keys End", "sleep 500",
                     "snap 03-end", "shot 03-end.png", "keys Esc", f"wait 30 {name}: Completed", "sleep 300",
                     "snap 04-review"] + close_review(f"{name}: Completed", "05") + FINISH)
    long_checks = [
        Check("screen", "03-result", long_menu, "64 more calls make the list longer than the window"),
        Check("screen", "03-result", "00401300 <- 00401180: call", "the first of the 64 added calls"),
        Check("screen", "03-end", "0040300C <- 00401108: call", "End shows the last row"),
        Check("screen", "04-review", f"{name}: Completed", "Escape in the list ends the module"),
        Check("unchanged", "where-long.exe", why="the module leaves the file as it was"),
    ]
    common = dict(module="WhereComesFrom", evidence="wherecomesfrom", arguments=["--mode", "decode"])
    return [
        Scenario(name="wherecomesfrom", input="pe.exe", steps=steps, checks=checks,
                 summary="References of the generated PE; Enter goes to one, a second run is left with Escape",
                 shots=result_shots(("03-result.png", "The module's list of references")), **common),
        Scenario(name="wherecomesfrom-long", input="where-long.exe", steps=long_steps, checks=long_checks,
                 summary="A list of 85 references that scrolls", shots=[("03-end.png", "End in a long list")],
                 **common),
    ]


def peverify_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "PE Verify 0.43", "PeVerify.hem"
    bad = files["pe-bad-section.exe"]
    zero = files["pe.exe"]
    # .reloc: raw data at C00, 400 bytes claimed, the file ends at E00.
    section = (f"SEC: #4: Section ({0xC00:08X}-{0xC00 + 0x400:08X}) is outside the file ({len(bad):08X})")
    steps = flow("pe-bad-section.exe", hem, name,
                 ["wait 20 is outside the file", "sleep 300", "snap 03-result", "shot 03-result.png"], ["keys Esc"],
                 again=["wait 20 is outside the file", "sleep 300", "snap 06-again"])
    checks = flow_checks("pe-bad-section.exe", name, again=True) + [
        Check("screen", "03-result", f"HDR: Checksum is zero ({pe_checksum(bad):08X})",
              "the CheckSum field is zero; the value is the checksum computed here"),
        Check("screen", "03-result", section, "the generator made .reloc claim more bytes than the file has"),
        Check("screen", "03-result", f"OVR: Tail shortage size {0x1000 - len(bad):08X}/512 before {0x1000:08X}",
              "the file lacks 200h bytes of the section"),
        Check("screen", "06-again", section, "the second run finds the same problem"),
    ]
    single = []
    for tag, file, expect, why in (
            ("zero-checksum", "pe.exe", f"HDR: Checksum is zero ({pe_checksum(zero):08X})",
             "the generated PE has no checksum; the value is the checksum computed here"),
            ("valid", "pe-checksum.exe", "", "a PE with its correct checksum has no findings")):
        one = (begin(file) + open_module(0, hem) + ["keys F5", "wait 20 Esc closes", "sleep 400", "snap 03-result",
                                                   "shot 03-result.png", "keys Esc", f"wait 30 {name}: Completed",
                                                   "sleep 300", "snap 04-review"]
               + close_review(f"{name}: Completed", "05") + FINISH)
        found = ([Check("screen", "03-result", expect, why)] if expect else
                 [Check("absent", "03-result", "HDR:", why), Check("absent", "03-result", "SEC:", why)])
        single.append(Scenario(name=f"peverify-{tag}", module="PeVerify", evidence="peverify", input=file,
                               arguments=["--mode", "decode"], steps=one,
                               checks=found + [Check("screen", "04-review", f"{name}: Completed", "the module ends"),
                                               Check("unchanged", file, why="the file stays as it was")],
                               summary=why[0].upper() + why[1:],
                               shots=[("03-result.png", "PE Verify on " + file)]))
    return [Scenario(name="peverify", module="PeVerify", evidence="peverify", input="pe-bad-section.exe",
                     arguments=["--mode", "decode"], steps=steps, checks=checks,
                     summary="A PE whose last section runs past the end of the file",
                     shots=result_shots(("03-result.png", "PE Verify's findings"))), *single]


def verinfox_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "VERSIONINFO Resource Viewer (Extended Version)", "verinfox.hem"
    title = f"Version Info Resource @ 0x{0xE00 + VERSION_DATA:08X}"
    address = f".{0x400000 + RSRC_RVA + VERSION_DATA:08X}"
    steps = flow("version.exe", hem, name, [f"wait 20 {title}", "sleep 400", "snap 03-result", "shot 03-result.png",
                                            "keys End", "sleep 400", "snap 03-end", "shot 03-end.png"],
                 ["keys F5"], again=[f"wait 20 {title}", "sleep 300", "snap 06-again"], leave_again=["keys Esc"])
    checks = flow_checks("version.exe", name, again=True) + [
        Check("screen", "03-result", title, "the resource data starts at file offset E60 of the generated PE"),
        Check("screen", "03-result", "FILEVERSION    {}, {}, {}, {}".format(*VERSION_FILE), "the generated file version"),
        Check("screen", "03-result", "PRODUCTVERSION {}, {}, {}, {}".format(*VERSION_PRODUCT),
              "the generated product version"),
        Check("screen", "03-result", 'BLOCK "040904B0"', "the generated string table"),
        Check("screen", "03-result", f'VALUE "{VERSION_STRINGS[0][0]}", "{VERSION_STRINGS[0][1]}"',
              "the first generated string"),
        Check("absent", "03-result", 'BLOCK "VarFileInfo"', "the window shows its first 17 lines"),
        Check("screen", "03-end", f'VALUE "{VERSION_STRINGS[-1][0]}", "{VERSION_STRINGS[-1][1]}"',
              "End scrolls to the last generated string"),
        Check("screen", "03-end", 'BLOCK "VarFileInfo"', "and to the VarFileInfo block"),
        Check("screen", "03-end", 'VALUE "Translation", 0x409', "with the generated translation"),
        Check("header", "05-editor", address, "F5 goes to the resource data, RVA 5060"),
        Check("header", "07-editor", address, "Escape leaves the cursor where it was"),
    ]
    none = (begin("pe.exe") + open_module(0, hem)
            + ["keys F5", "wait 20 does not contain any VS_VERSIONINFO", "sleep 300", "snap 03-result",
               "shot 03-result.png", "keys Esc", f"wait 30 {name}: Completed", "sleep 300", "snap 04-review"]
            + close_review(f"{name}: Completed", "05") + FINISH)
    common = dict(module="VerInfoX", evidence="verinfox", arguments=["--mode", "decode"])
    return [
        Scenario(name="verinfox", input="version.exe", steps=steps, checks=checks,
                 summary="A PE with a generated version resource; F5 goes to it",
                 shots=result_shots(("03-result.png", "The version resource as a resource script"),
                                    ("03-end.png", "The end of the resource script after End")), **common),
        Scenario(name="verinfox-none", input="pe.exe", steps=none,
                 checks=[Check("screen", "03-result", "Current file does not contain any VS_VERSIONINFO resources",
                               "the generated PE has no resources"),
                         Check("screen", "04-review", f"{name}: Completed", "the module ends"),
                         Check("unchanged", "pe.exe", why="the file stays as it was")],
                 summary="A PE without resources", shots=[("03-result.png", "No version resource")], **common),
    ]


def mapandjump_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Map and Jump", "MapAndJump.hem"
    # 64 KiB in 1024 blocks of 64 bytes, 64 blocks to a row: three blocks
    # right and one row down is block 67, at 10C0.
    block = 3 + 64
    target = block * 64
    steps = flow("map.bin", hem, name,
                 ["wait 20 Block #0: 0x00000000...0x0000003F", "sleep 400", "snap 03-result", "shot 03-result.png",
                  "keys Right Right Right Down", "sleep 500", "snap 03-moved", "shot 03-moved.png"], ["keys Enter"],
                 again=["wait 20 Block #", "sleep 400", "snap 06-again"], leave_again=["keys Esc"])
    checks = flow_checks("map.bin", name, again=True) + [
        Check("screen", "03-result", "Block #0: 0x00000000...0x0000003F", "the map starts at the first block"),
        Check("screen", "03-moved", f"Block #{block}: 0x{target:08X}...0x{target + 63:08X}",
              "three blocks right and one row of 64 blocks down"),
        Check("header", "05-editor", f"{target:08X}", "Enter goes to the block"),
        Check("header", "07-editor", f"{target:08X}", "Escape leaves the cursor where it was"),
    ]
    small = (begin("data.bin") + open_module(0, hem)
             + ["keys F5", "wait 20 refreshingly small", "sleep 300", "snap 03-result", "shot 03-result.png",
                "keys Esc", f"wait 30 {name}: ", "sleep 300", "snap 04-review"] + FINISH)
    common = dict(module="MapAndJump", evidence="mapandjump", arguments=["--mode", "hex"])
    return [
        Scenario(name="mapandjump", input="map.bin", steps=steps, checks=checks,
                 summary="A 64 KiB file of four kinds of data; the map goes to block 67",
                 shots=result_shots(("03-moved.png", "The map with block 67 selected")), **common),
        Scenario(name="mapandjump-small", input="data.bin", steps=small,
                 checks=[Check("screen", "03-result", "refreshingly small", "the module needs a bigger file"),
                         Check("unchanged", "data.bin", why="the file stays as it was")],
                 summary="A 256-byte file", shots=[("03-result.png", "The module refuses a small file")], **common),
    ]


def map_names() -> list[str]:
    return [symbol for _, _, symbol, _ in MAP_SYMBOLS]


def loadmapex_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "LoadMapEx 1.00", "LoadMapEx.hem"
    names = map_names()
    pick = ["wait 20 .MAP FILE TYPE SELECTION", "sleep 300", "snap 03-type", "shot 03-type.png", "keys Enter",
            "wait 20 Map file was parsed successfully", "sleep 300", "snap 03-result"]
    steps = flow("pe.exe", hem, name, pick, ["keys Enter"], keep=True,
                 again=["wait 20 .MAP FILE TYPE SELECTION", "keys Esc"], leave_again=[])
    checks = flow_checks("pe.exe", name, kept=True, again=True) + [
        Check("screen", "03-type", "Visual C/C++ or MASM", "the module asks for the kind of map file"),
        Check("screen", "04-review", f"{len(names) + 1} names", "the six symbols of pe.map and ___ImageBase"),
        Check("screen", "04-kept", "F4 remove", "F4 keeps the names"),
        Check("any", "05-editor", "|".join(names + [n.lstrip("_") for n in names]),
              "the code of pe.exe shows names from the map"),
    ]
    bad = (begin("pe.exe") + open_module(0, hem)
           + ["keys F5", "wait 20 Unknown .MAP file type!", "sleep 300", "snap 03-result", "shot 03-result.png",
              "keys Enter", "wait 20 Map file was parsed", "keys Enter", f"wait 30 {name}: Completed", "sleep 300",
              "snap 04-review"] + close_review(f"{name}: Completed", "05") + FINISH)
    common = dict(module="LoadMapEx", evidence="loadmapex", input="pe.exe",
                  arguments=["--mode", "decode", "--offset", "0x400"])
    return [
        Scenario(name="loadmapex", extra=(("pe.map", "pe.map"),), steps=steps, checks=checks,
                 summary="A Microsoft linker map of the generated PE; F4 keeps its names; a second run is canceled",
                 shots=result_shots(("03-type.png", "The kind of map file"),
                                    ("04-review.png", "The names the module gave")), **common),
        Scenario(name="loadmapex-not-a-map", extra=(("garbage.map", "pe.map"),), steps=bad,
                 checks=[Check("screen", "03-result", "Unknown .MAP file type!", "the text is no map file"),
                         Check("absent", "04-review", " names,", "the module gives no names"),
                         Check("unchanged", "pe.exe", why="the file stays as it was")],
                 summary="Text that is no map file", shots=[("03-result.png", "LoadMapEx does not know the file")],
                 **common),
    ]


def namespemap_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Names PE (map) 1.30", "NamesPeMap.hem"
    names = map_names()
    run = ["wait 20 Select map-file", "sleep 300", "snap 03-path", "shot 03-path.png", "keys Enter",
           "wait 20 Errors report", "sleep 300", "snap 03-result", "shot 03-result.png"]
    steps = flow("pe.exe", hem, name, run, ["keys Esc"], keep=True,
                 again=["wait 20 Select map-file", "keys Esc"], leave_again=[], outcome_again="Completed")
    checks = flow_checks("pe.exe", name, kept=True, again=True) + [
        Check("screen", "03-path", "pe.map", "the module offers the map next to the file"),
        Check("screen", "03-result", "___ImageBase", "the linker's symbol in segment 0 is no address of the PE"),
        Check("screen", "03-result", "Errors and collisions: 1", "only ___ImageBase is refused"),
        Check("screen", "04-review", f"{len(names)} names", "the six symbols of pe.map"),
        Check("any", "05-editor", "|".join(names + [n.lstrip("_") for n in names]),
              "the code of pe.exe shows names from the map"),
    ]
    bad = (begin("pe.exe") + open_module(0, hem)
           + ["keys F5", "wait 20 Select map-file", "keys Enter", f"wait 30 {name}: Failed", "sleep 300",
              "snap 04-review", "shot 04-review.png"] + close_review(f"{name}: Failed", "05") + FINISH)
    common = dict(module="NamesPeMap", evidence="namespemap", input="pe.exe",
                  arguments=["--mode", "decode", "--offset", "0x400"])
    return [
        Scenario(name="namespemap", extra=(("pe.map", "pe.map"),), steps=steps, checks=checks,
                 summary="A Microsoft linker map of the generated PE; F4 keeps its names; a second run is canceled",
                 shots=result_shots(("03-result.png", "The module's report of what it refused")), **common),
        Scenario(name="namespemap-not-a-map", extra=(("garbage.map", "pe.map"),), steps=bad,
                 checks=[Check("screen", "04-review", f"{name}: Failed: No line with 'Address' found",
                               "the text is no map file"),
                         Check("unchanged", "pe.exe", why="the file stays as it was")],
                 summary="Text that is no map file", shots=[("04-review.png", "The module fails on the text")],
                 **common),
    ]


def dsymload_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Load debug symbols as HEIW local names", "DSymLoad.hem"
    symbols = json.loads(files["symbols.json"])["symbols"]
    short = [symbol for symbol in symbols if len(symbol) <= 160]
    long_at = int(symbols[LONG_NAME]["address"], 16) - 0x400000 - 0x1000 + 0x400
    options = "DSymLoad: Load Options"
    steps = flow("symbols.exe", hem, name, [f"wait 20 {options}", "sleep 400", "snap 03-options",
                                            "shot 03-options.png", "keys F12"], [], keep=True,
                 again=[f"wait 20 {options}", "sleep 300", "snap 06-again"], leave_again=["keys Esc"],
                 quiet_again=True)
    checks = flow_checks("symbols.exe", name, kept=True, again=True, quiet_again=True) + [
        Check("screen", "04-review", f"{len(short)} names", "the PDB has these symbols up to 160 bytes long"),
        Check("screen", "04-review", f"refused a name at {long_at:X}",
              "hiewbie takes names up to 160 bytes; the long function is at this file offset"),
        Check("any", "05-editor", "|".join(short), "the code shows names from the PDB"),
    ]
    nopdb = (begin("symbols.exe") + open_module(0, hem)
             + ["keys F5", f"wait 20 {options}", "keys F12", "wait 30 Debug symbols are not loaded", "sleep 300",
                "snap 03-result", "shot 03-result.png", "keys Esc", f"wait 30 {name}: ", "sleep 300",
                "snap 04-review"] + FINISH)
    common = dict(module="DSymLoad", evidence="dsymload", input="symbols.exe", companions=("mods/DSymLoad.ini",),
                  arguments=["--mode", "decode", "--offset", "0x400"])
    return [
        Scenario(name="dsymload", extra=(("symbols.pdb", "symbols.pdb"),), steps=steps, checks=checks,
                 summary="A program built with clang and lld-link and its PDB; F4 keeps the names",
                 shots=result_shots(("03-options.png", "DSymLoad's options"),
                                    ("04-review.png", "The names the module gave")), **common),
        Scenario(name="dsymload-no-pdb", steps=nopdb,
                 checks=[Check("screen", "03-result", "Debug symbols are not loaded", "the PDB is missing"),
                         Check("unchanged", "symbols.exe", why="the file stays as it was")],
                 summary="The same program without its PDB",
                 shots=[("03-result.png", "No PDB, no symbols")], **common),
    ]


HASH_RANGE = (0x10, 0x20)


def hash_lines(data: bytes) -> list[str]:
    """The values of HashCalc's result computed here: hashlib and a CRC
    model with the dialog's default parameters."""
    def crc(width, poly, init, refin, refout, xorout):
        top, mask, reg = 1 << (width - 1), (1 << width) - 1, init
        for byte in data:
            if refin:
                byte = int(f"{byte:08b}"[::-1], 2)
            reg ^= byte << (width - 8)
            for _ in range(8):
                reg = ((reg << 1) ^ poly) & mask if reg & top else (reg << 1) & mask
        if refout:
            reg = int(f"{reg:0{width}b}"[::-1], 2)
        return reg ^ xorout
    spaced = lambda value: " ".join(f"{b:02x}" for b in value.to_bytes(4, "big"))
    return [f"RANGE: [0x{HASH_RANGE[0]:x}...0x{HASH_RANGE[1] - 1:x}]",
            *[hashlib.new(kind, data).hexdigest() for kind in ("md5", "sha1", "sha256", "sha384", "sha512")],
            f"CRC32: {spaced(crc(32, 0x04C11DB7, 0xFFFFFFFF, False, False, 0))}",
            f"CRC<T>: {spaced(crc(32, 0xEDB88320, 0xFFFFFFFF, True, True, 0))}"]


def hashcalc_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Hash Calculator", "HashCalc.hem"
    select = "Select Hash Algorithms"
    run = [f"window 20 select {select}", "sleep 500", "photo select 03-select.png", "press select 1",
           "sleep 2500", "window 20 result", "list 03-result.txt", "shot 03-result.png"]
    steps = flow("data.bin", hem, name, run, ["close result", "closed 10 result"],
                 again=[f"window 20 again {select}", "sleep 300", "list 06-again.txt", "press again 2"], leave_again=[],
                 quiet=True, quiet_again=True)
    steps = steps[:5] + ["keys * Right*15 *", "sleep 400", "snap 00-block"] + steps[5:]
    checks = flow_checks("data.bin", name, again=True, quiet=True, quiet_again=True) + [
        *[Check("controls", "03-result.txt", line, "computed here from bytes 10 to 1F")
          for line in hash_lines(files["data.bin"][slice(*HASH_RANGE)])],
        Check("controls", "06-again.txt", select, "the second run shows the dialog, and Cancel ends it"),
    ]
    return [Scenario(name="hashcalc", module="HashCalc", evidence="hashcalc", input="data.bin",
                     arguments=["--mode", "hex", "--offset", "0x10"], steps=steps, checks=checks,
                     summary="Hashes of the block 10 to 1F of bytes 00 to FF; a second run is canceled",
                     shots=result_shots(("03-select.png", "The algorithms"), ("03-result.png", "The hashes"),
                                        quiet=True))]


# MSVC Demangler: the names of undec.bin and what llvm-undname 23 makes of
# them. The kit runs llvm-undname, if it finds it, to check this table.
DEMANGLED = {
    "?probe@@YAHH@Z": "int __cdecl probe(int)",
    "??0Widget@hiewbie@@QAE@XZ": "public: __thiscall hiewbie::Widget::Widget(void)",
    "?Get@Widget@hiewbie@@QBEHXZ": "public: int __thiscall hiewbie::Widget::Get(void) const",
    "?Sum@hiewbie@@YGHHH@Z": "int __stdcall hiewbie::Sum(int, int)",
}


def undecorated_check() -> None:
    import subprocess
    tool = shutil.which("llvm-undname")
    if not tool:
        return
    for name, text in DEMANGLED.items():
        lines = subprocess.run([tool], input=name + "\n", capture_output=True, text=True, check=True).stdout
        if text not in lines.splitlines():
            raise SystemExit(f"llvm-undname makes something else of {name}")


def undec_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "MSVC Demangler/Undecorator", "MSVCUndec.hem"
    first, second = DECORATED_NAMES[1], DECORATED_NAMES[2]
    steps = flow("undec.bin", hem, name, ["window 20 undec", "sleep 800", "list 03-result.txt", "shot 03-result.png"],
                 ["close undec", "closed 10 undec"],
                 between=["keys Down*4", "sleep 400", "snap 05-moved"],
                 again=["window 20 again", "sleep 800", "list 06-again.txt", "shot 06-again.png"],
                 leave_again=["close again", "closed 10 again"], quiet=True, quiet_again=True)
    checks = flow_checks("undec.bin", name, again=True, quiet=True, quiet_again=True) + [
        Check("controls", "03-result.txt", first, "the name at the cursor, offset 40"),
        Check("names", "03-result.txt", DEMANGLED[first], "llvm-undname gives the same name, spaces aside"),
        Check("controls", "06-again.txt", second, "the name at offset 80 after the cursor moved"),
        Check("names", "06-again.txt", DEMANGLED[second], "llvm-undname gives the same name, spaces aside"),
    ]
    return [Scenario(name="msvc-demangler", module="MSVCUndec", evidence="msvc-demangler", input="undec.bin",
                     arguments=["--mode", "hex", "--offset", "0x40"], steps=steps, checks=checks,
                     summary="Two decorated names at the cursor, in two runs",
                     shots=result_shots(("03-result.png", "The undecorated name"),
                                        ("06-again.png", "The next name in a second run"), quiet=True))]


def die_entropy(data: bytes) -> str:
    """The entropy that Detect It Easy prints: it starts the sum at
    1/ln(2) instead of 0, so the value is Shannon's plus log2(e)/size."""
    return f"{entropy(data) + 1 / math.log(2) / len(data):.6f}"


def die_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Detect It Easy", "DIE_Hem.hem"
    common = dict(module="DIE", evidence="detect-it-easy", arguments=["--mode", "hex"],
                  folders=(("DetectItEasy.zip", "DIE_Hem/die/", "Hem/die"),),
                  app_local=(("MSVCR100.dll", "Hem/die"), ("MSVCP100.dll", "Hem/die")))
    run = ["wait 90 Result", "sleep 400", "snap 03-result", "shot 03-result.png"]
    steps = flow("files.zip", hem, name, run, ["keys Esc"],
                 again=["wait 90 Result", "sleep 300", "snap 06-again"])
    plans = [Scenario(
        name="detect-it-easy", input="files.zip", steps=steps,
        checks=flow_checks("files.zip", name, again=True) + [
            Check("screen", "03-result", "Binary: archive: ZIP", "zip.sg of DIE's database matches PK at offset 0"),
            Check("near", "03-result", f"Entropy:|{die_entropy(files['files.zip'])}|0.00001",
                  "computed here; DIE's sum differs in the sixth decimal"),
            Check("screen", "06-again", "Binary: archive: ZIP", "the second run gives the same")],
        summary="A generated ZIP; a second run in the same session",
        shots=result_shots(("03-result.png", "DIE's result")), **common)]
    for tag, file, line, why in (("png", "image.png", "Binary: image: PNG", "png.sg matches the PNG signature"),
                                 ("text", "text.txt", "Binary: format: plain text", "the file is ASCII text"),
                                 ("pe", "pe.exe", "PE: ", "DIE reads the file as PE")):
        one = (begin(file) + open_module(0, hem) + ["keys F5", *run, "keys Esc", f"wait 30 {name}: Completed",
                                                   "sleep 300", "snap 04-review"]
               + close_review(f"{name}: Completed", "05") + FINISH)
        plans.append(Scenario(
            name=f"detect-it-easy-{tag}", input=file, steps=one,
            checks=[Check("screen", "03-result", line, why),
                    Check("near", "03-result", f"Entropy:|{die_entropy(files[file])}|0.00001",
                          "computed here; DIE's sum differs in the sixth decimal"),
                    Check("screen", "04-review", f"{name}: Completed", "the module ends"),
                    Check("unchanged", file, why="the file stays as it was")],
            summary=f"{INPUT_NOTES[file][0].upper()}{INPUT_NOTES[file][1:]}",
            shots=[("03-result.png", f"DIE on {file}")], **common))
    return plans


LUA = dict(peers=("SciView", "HiewLua"), companions=("HiewLua.dll", "LuaScripts/CalcLuatorInit.lua"))


def peers(*names: str) -> list[str]:
    """Consent to the peers that a module asks for, once each."""
    steps = []
    for index, peer in enumerate(names):
        steps += [f"wait 20 Load {peer}.hem as a peer?", "sleep 300"]
        if index == 0:
            steps += ["snap 03-peer", "shot 03-peer.png"]
        steps += ["keys F5"]
    return steps


def calcluator_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Lua Calculator", "CalcLuator.hem"
    size = len(files["data.bin"])
    script = "print(6*7, hiew.filesizelo, hiew.offsetlo)"
    run = peers("SciView", "HiewLua") + [
        "window 30 sci SciView", "sleep 1500", "photo sci 03-sciview.png",
        "keyto sci SciView 23,0D", f"chars sci SciView {script}", "keyto sci SciView 74", "sleep 2000",
        "list 03-result.txt", "photo sci 03-result.png",
        "keyto sci SciView 0D", "chars sci SciView hiew.setoffset(64)", "keyto sci SciView 74", "sleep 1000",
    ]
    leave = ["keyto sci SciView 0D", "chars sci SciView hiew.exit()", "keyto sci SciView 74", "closed 20 sci"]
    steps = flow("data.bin", hem, name, run, leave)
    checks = flow_checks("data.bin", name) + [
        Check("screen", "03-peer", "Load SciView.hem as a peer?", "CalcLuator asks for SciView, which hiewbie loads "
              "only with consent"),
        Check("controls", "03-result.txt", f"42\t{size}\t0", "Lua computed 6*7 and read the size and the offset"),
        Check("header", "05-editor", "00000040", "hiew.setoffset(64) moved the cursor"),
    ]
    return [Scenario(name="calcluator", module="CalcLuator", evidence="calcluator", input="data.bin",
                     arguments=["--mode", "hex"], steps=steps, checks=checks,
                     summary="A Lua script in SciView through HiewLua: a sum, the file size, the offset and a move",
                     shots=result_shots(("03-peer.png", "Consent to load a peer"),
                                        ("03-result.png", "The script and its output")), **LUA)]


def templuator_plans(files: dict[str, bytes]) -> list[Scenario]:
    name, hem = "Programmable Template Viewer", "TempLuator.hem"
    run = peers("SciView", "HiewLua") + [
        "window 30 select Select Template", "sleep 500", "photo select 03-select.png", "list 03-templates.txt",
        "tree select 1000 0", "sleep 800", "keyid select 1001 23,0D",
        "window 30 view SciView", "sleep 3000", "list 03-result.txt", "photo view 03-result.png",
    ]
    # Escape in SciView's editor closes its window.
    leave = ["keyto view SciView 1B", "closed 10 view"]
    steps = flow("files.zip", hem, name, run, leave, row=2)
    checks = flow_checks("files.zip", name) + [
        Check("controls", "03-templates.txt", "Select Template", "TempLuator lists its templates"),
        Check("controls", "03-result.txt", "hiewbie.txt", "the ZIP template names the first file"),
        Check("controls", "03-result.txt", "lines.txt", "the ZIP template names the second file"),
    ]
    return [Scenario(name="templuator", module="TempLuator", evidence="templuator", input="files.zip",
                     arguments=["--mode", "hex"], steps=steps, checks=checks,
                     summary="The ZIP template on a generated ZIP, through SciView and HiewLua",
                     folders=(("TempLuator103.zip", "LuaScripts/TempLuator/", "LuaScripts/TempLuator"),),
                     shots=result_shots(("03-select.png", "The templates"), ("03-result.png", "The ZIP template")),
                     **LUA)]


ENTROPY_TITLE = "Hiew Entropy Analyzer"
# Where the double click lands, as fractions of the graph control. The graph
# draws its 16 points over 15 intervals of its width, from x 28.5 to 620 of
# the window's 656 pixels, and a block holds its value up to the next point,
# so block 10 spans x 422 to 462; this is its middle.
GRAPH_CLICK = (0.676, 0.45)


def entropy_levels(data: bytes) -> list[int]:
    return [round(entropy(data[i * ENTROPY_BLOCK:(i + 1) * ENTROPY_BLOCK]) / 8 * 255)
            for i in range(len(data) // ENTROPY_BLOCK)]


def desktop_plans(files: dict[str, bytes]) -> list[Scenario]:
    """#574: EntropyAnalyzer and PInvoker."""
    viewers = dict(app_local=(("MSVCR100.dll", "Hem"),))
    x, y = GRAPH_CLICK
    run = [f"window 90 graph {ENTROPY_TITLE}", "sleep 5000", "photo graph 03-result.png", "list 03-result.txt",
           f"dblclick graph WindowsForms10 {x} {y}"]
    leave = ["?closed 8 graph", "?close graph", "?closed 8 graph"]
    again = [f"window 90 again {ENTROPY_TITLE}", "sleep 3000", "photo again 06-again.png", "key again 1B"]
    leave_again = ["?closed 8 again", "?close again", "?closed 8 again"]
    entropy_steps = flow("entropy.bin", "Entropy.hem", "Entropy Analyzer", run, leave, again=again,
                         leave_again=leave_again, quiet=True, quiet_again=True)
    levels = ",".join(map(str, entropy_levels(files["entropy.bin"])))
    entropy_checks = flow_checks("entropy.bin", "Entropy Analyzer", again=True, quiet=True, quiet_again=True) + [
        Check("strip", "03-result.png", levels, "256-byte block entropies computed here, as gray levels"),
        Check("header", "04-review", "00000A", "a double click on block 10 goes into it, A00 to AFF"),
    ]
    small = (begin("data.bin") + open_module(0, "Entropy.hem")
             + ["keys F5", "wait 20 Size of data available for analysis is too small", "sleep 300", "snap 03-result",
                "shot 03-result.png", "keys Esc", "sleep 1500", "snap 04-review"] + FINISH)
    warning = "PInvoker Warning"
    viewer = "PInvoker:"
    p_run = [f"window 60 warning {warning}", "photo warning 03-warning.png", "press warning 6", "closed 10 warning",
             f"window 90 viewer {viewer}", "sleep 5000", "text viewer 03-result.txt", "photo viewer 03-result.png"]
    p_leave = ["close viewer", "closed 10 viewer"]
    p_again = [f"window 60 warning2 {warning}", "press warning2 7", "closed 10 warning2"]
    p_steps = flow("pinvoke.exe", "PInvoker.hem", "PInvoke Viewer", p_run, p_leave, again=p_again, leave_again=[],
                   quiet=True, quiet_again=True)
    p_checks = flow_checks("pinvoke.exe", "PInvoke Viewer", again=True, quiet=True, quiet_again=True) + [
        *[Check("controls", "03-result.txt", entry, "pinvoke.cs declares this entry") for entry in PINVOKE_ENTRIES],
        *[Check("controls", "03-result.txt", library, "pinvoke.cs names this library")
          for library in ("kernel32.dll", "user32.dll", "hiewbie_probe.dll")],
    ]
    return [
        Scenario(name="entropy-analyzer", module="Entropy", evidence="entropy-analyzer", input="entropy.bin",
                 arguments=["--mode", "hex"], steps=entropy_steps, checks=entropy_checks,
                 companions=("EntropyViewer.dll", "EntropyViewer.cfg"),
                 summary="4 KiB of four kinds of data; a double click goes to block 10; Escape closes a second run",
                 shots=result_shots(("03-result.png", "The graph and the strip of block entropies"), quiet=True),
                 **viewers),
        Scenario(name="entropy-analyzer-small", module="Entropy", evidence="entropy-analyzer", input="data.bin",
                 arguments=["--mode", "hex"], steps=small, companions=("EntropyViewer.dll", "EntropyViewer.cfg"),
                 checks=[Check("screen", "03-result", "Size of data available for analysis is too small",
                               "256 bytes are too few"),
                         Check("unchanged", "data.bin", why="the file stays as it was")],
                 summary="A 256-byte file", shots=[("03-result.png", "Too little data")], **viewers),
        Scenario(name="pinvoke-viewer", module="PInvoker", evidence="pinvoke-viewer", input="pinvoke.exe",
                 compile="pinvoke.cs", arguments=["--mode", "hex"], steps=p_steps, checks=p_checks,
                 companions=("PInvokerViewer.dll", "PInvokerViewer.cfg"),
                 summary="A .NET program with four P/Invoke declarations; a second run declines the warning",
                 shots=result_shots(("03-warning.png", "PInvoker's warning"),
                                    ("03-result.png", "The P/Invoke entries"), quiet=True), **viewers),
    ]


def pyhiew_plans(files: dict[str, bytes]) -> list[Scenario]:
    data = files["data.bin"][0x20:0x30]
    line = " ".join(f"{b:02X}" for b in data) + f" sum {sum(data)}"
    plans = []
    for name, module, title, python, archive, folder in (
            ("pyhiew-python27", "pyhiew", "Python Hiew", "python-2.7.18.msi", "pyhiew030.zip", "PyHiew"),
            ("pyhiew-python25", "pyhiew-python25", "Python Hiew", "python-2.5.4.msi", "pyhiew030.zip",
             "PyHiew"),
            ("pyhiew-python3", "pyhiew-0.5.1", "Python Hiew", "python-3.15.3-embed-win32.zip",
             "pyhiew-v0.5.1.zip", "pyhiew")):
        run = ["wait 60 Script browser", "sleep 400", "snap 03-browser", "shot 03-browser.png", "keys Enter",
               "wait 20 hiewbie probe", "sleep 300", "snap 03-result", "shot 03-result.png"]
        steps = flow("data.bin", "pyhiew.hem", title, run, ["keys Enter"],
                     again=["wait 60 Script browser", "sleep 300", "snap 06-again"], leave_again=["keys Esc"],
                     quiet=True, quiet_again=True)
        checks = flow_checks("data.bin", title, again=True, quiet=True, quiet_again=True) + [
            Check("screen", "03-browser", "hiewbie_probe", "the script browser lists the one script of the run"),
            Check("screen", "03-result", line, "bytes 20 to 2F of data.bin and their sum, computed here"),
            Check("header", "04-review", "00000040", "the script's ReturnOffset(0x40) moved the cursor"),
            Check("screen", "06-again", "hiewbie_probe", "a second run shows the browser again"),
            Check("header", "06-review", "00000040", "Escape in the browser runs nothing"),
        ]
        members = tuple((archive, f"{folder}/{file}", f"{folder}/{file}")
                        for file in ("hiew.py", "init.py", "scriptbrowser.py"))
        plans.append(Scenario(
            name=name, module=module, evidence="pyhiew", input="data.bin", arguments=["--mode", "hex"],
            steps=steps, checks=checks, members=members, python=python,
            extra=(("hiewbie_probe.py", f"{folder}/hiewbie_probe.py"),),
            summary=f"pyhiew with {python}: the script browser runs a script written for the qualification",
            shots=result_shots(("03-browser.png", "pyhiew's script browser"),
                               ("03-result.png", "The script's message"), quiet=True)))
    return plans


def elevate_plans(files: dict[str, bytes]) -> list[Scenario]:
    """Elevate starts hiewbie.exe again with the runas verb. The desktop's
    user is not an administrator, so Windows asks for an administrator's
    credentials on the secure desktop, where no program of the user can
    answer. A person answers No; the run waits up to ten minutes for it."""
    hem = "Elevate.hem"

    def denied(tag: str) -> list[str]:
        return ["keys F5", "sleep 2000", "count consent", f"mark {tag}: answer No in the UAC prompt",
                "wait 600 Elevate:", "sleep 600", f"snap {tag}-review", f"shot {tag}-review.png", "count hiewbie",
                # A review ("HEM module") goes back to the catalog with Escape and
                # the catalog closes with another; a quiet end is already in the
                # editor, where Escape would quit.
                "ifsee HEM Esc", "sleep 600", f"snap {tag}-catalog", "ifsee Extensions Esc", "sleep 600",
                f"snap {tag}-editor"]

    steps = begin("data.bin") + open_module(0, hem) + [
        "sleep 400", "snap 01-consent", "shot 01-consent.png",
        "keys Esc", "sleep 800", "snap 02-canceled", *state("canceled"),
    ] + open_module(0, hem) + denied("04") + state("closed") + open_module(0, hem) + denied("06") + state("end") + [
        "keys Down", "sleep 400", "snap 08-down"] + FINISH
    checks = [
        Check("screen", "01-consent", "SHA-256", "the consent dialog names the module and its hash"),
        Check("absent", "02-canceled", "Run the HEM module", "Escape in hiewbie's consent dialog cancels"),
        Check("log", "", "helpers canceled: 0", "no helper runs after the cancel"),
        Check("log", "", "count consent: 1", "Windows shows its UAC prompt when the module asks for runas"),
        Check("screen", "04-review", "Elevate: completed; the document is unchanged",
              "Elevate returns after the denied prompt without a message of its own"),
        Check("log", "", "count hiewbie: 1", "no elevated copy of the editor started"),
        Check("absent", "04-editor", "Extensions", "the review and the catalog close"),
        Check("log", "", "helpers closed: 0", "the helper ends with the module"),
        Check("screen", "06-review", "Elevate: completed; the document is unchanged",
              "a second run in the same session asks and ends the same way"),
        Check("log", "", "helpers end: 0", "the helper of the second run ends too"),
        Check("unchanged", "data.bin", why="the module leaves the file as it was"),
    ]
    return [Scenario(name="elevate", module="Elevate", evidence="elevate", input="data.bin",
                     arguments=["--mode", "hex"], companions=("mods/Elevate.ini",), steps=steps, checks=checks,
                     summary="Elevate asks Windows to start hiewbie as administrator; the UAC prompt is denied, twice",
                     shots=[("01-consent.png", "F11 asks for consent before the module runs"),
                            ("04-review.png", "hiewbie after Windows' prompt was denied")])]


# What a module's report says about its status beyond the checks, when the
# module could not do its work for a reason outside hiewbie.
STATUS_NOTES: dict[str, str] = {}
# Ledger status for a module whose checks passed but whose own work was blocked.
LEDGER_STATUS: dict[str, str] = {}


def sector_plans(files: dict[str, bytes]) -> list[Scenario]:
    """SECTOR on the test desktop, which the owner allowed: logical drive C,
    sector 0, one sector, as the desktop's standard user."""
    hem = "SECTOR.hem"
    name = "SECTOR.HEM - Reads sector(s) of drive to a file"
    module = reference.DOSPROG["SECTOR"][3]
    steps = begin("data.bin") + open_module(0, hem) + [
        "sleep 400", "snap 01-consent", "shot 01-consent.png",
        "keys Esc", "sleep 800", "snap 02-canceled", *state("canceled"),
    ] + open_module(0, hem) + [
        "keys F5", "wait 20 LogicalDrive", "sleep 400", "snap 03-menu", "shot 03-menu.png", "keys Down Enter",
        "wait 20 SECTOR:", "sleep 400", "snap 03-prompt", "shot 03-prompt.png", "keys Enter",
        "wait 60 drive to a file:", "sleep 600", "snap 04-review", "shot 04-review.png",
        "ifsee HEM Esc", "sleep 600", "snap 05-catalog", "ifsee Extensions Esc", "sleep 600", "snap 05-editor",
        *state("closed"),
    ] + open_module(0, hem) + [
        "keys F5", "wait 20 LogicalDrive", "sleep 400", "snap 06-menu", "keys Esc",
        "wait 30 drive to a file:", "sleep 600", "snap 06-review", "shot 06-review.png",
        "ifsee HEM Esc", "sleep 600", "snap 07-catalog", "ifsee Extensions Esc", "sleep 600", "snap 07-editor",
        *state("end"), "keys Down", "sleep 400", "snap 08-down",
    ] + FINISH
    checks = [
        Check("screen", "01-consent", "Run the HEM module SECTOR.hem?", "hiewbie offers to run it like any module"),
        Check("screen", "01-consent", module, "the dialog shows the pinned SHA-256 of SECTOR.HEM"),
        Check("absent", "02-canceled", "Run the HEM module", "Escape in the consent dialog cancels"),
        Check("log", "", "helpers canceled: 0", "no helper runs after the cancel"),
        Check("screen", "03-menu", "PhisicalDrive", "SECTOR offers physical drives"),
        Check("screen", "03-menu", "LogicalDrive", "and logical drives"),
        Check("screen", "03-prompt", "Drive: C", "it asks for the drive, the first sector and the count"),
        Check("screen", "04-review", f"{name}: Failed: Error", "hiewbie shows the module's own error"),
        Check("screen", "04-review", "opening selected device C:", "Windows refused to open drive C for the standard user"),
        Check("absent", "05-editor", "Extensions", "the review and the catalog close"),
        Check("log", "", "helpers closed: 0", "the helper ends with the module"),
        Check("screen", "06-menu", "LogicalDrive", "a second run in the same session shows the menu again"),
        Check("screen", "06-review", f"{name}: Failed: Aborted by", "Escape in SECTOR's menu ends the module"),
        Check("absent", "07-editor", "Extensions", "the editor is back after the second run"),
        Check("log", "", "helpers end: 0", "the helper of the second run ends too"),
        Check("unchanged", "data.bin", why="the open file stays as it was"),
        Check("nothing_written", "written files", why="SECTOR wrote no sector file, since it could not read one"),
    ]
    sector_file = "LogicalDrive_C_sect_00000_n_001"
    admin_steps = begin("data.bin") + open_module(0, hem) + [
        "sleep 400", "snap 01-consent", "keys Esc", "sleep 800", "snap 02-canceled", *state("canceled"),
    ] + open_module(0, hem) + [
        "keys F5", "wait 20 LogicalDrive", "sleep 400", "snap 03-menu", "keys Down Enter",
        "wait 20 SECTOR:", "sleep 400", "snap 03-prompt", "keys Enter",
        "wait 60 Created file", "sleep 400", "snap 04-created", "shot 04-created.png", "keys Enter",
        "wait 60 drive to a file:", "sleep 600", "snap 04-review", "shot 04-review.png",
        "ifsee HEM Esc", "sleep 600", "snap 05-catalog", "ifsee Extensions Esc", "sleep 600", "snap 05-editor",
        *state("closed"),
    ] + open_module(0, hem) + [
        "keys F5", "wait 20 LogicalDrive", "sleep 400", "snap 06-menu", "keys Esc",
        "wait 30 drive to a file:", "sleep 600", "snap 06-review",
        "ifsee HEM Esc", "sleep 600", "snap 07-catalog", "ifsee Extensions Esc", "sleep 600", "snap 07-editor",
        *state("end"), "keys Down", "sleep 400", "snap 08-down",
    ] + FINISH
    admin_checks = [
        Check("screen", "01-consent", module, "the consent dialog shows the pinned SHA-256 of SECTOR.HEM"),
        Check("absent", "02-canceled", "Run the HEM module", "Escape in the consent dialog cancels"),
        Check("log", "", "helpers canceled: 0", "no helper runs after the cancel"),
        Check("screen", "03-prompt", "Drive: C", "SECTOR asks for the drive, the first sector and the count"),
        Check("screen", "04-created", f"Created file {sector_file}", "SECTOR names the file it wrote"),
        Check("screen", "04-review", f"{name}: Completed", "hiewbie reports that the module completed"),
        Check("absent", "04-review", "Error opening selected device", "Windows let the administrator open drive C"),
        Check("sector_file", "written files", sector_file,
              "SECTOR wrote sector 0 of drive C, byte for byte what an independent read gives"),
        Check("boot_sector", "written files", sector_file, "the file is the NTFS boot sector of drive C"),
        Check("absent", "05-editor", "Extensions", "the review and the catalog close"),
        Check("log", "", "helpers closed: 0", "the helper ends with the module"),
        Check("screen", "06-review", f"{name}: Failed: Aborted by", "a second run, canceled in SECTOR's menu"),
        Check("log", "", "helpers end: 0", "the helper of the second run ends too"),
        Check("unchanged", "data.bin", why="the open file stays as it was"),
    ]
    admin = Scenario(name="sector-admin", module="SECTOR", evidence="sector", input="data.bin",
                     arguments=["--mode", "hex"], steps=admin_steps, checks=admin_checks, raw_read="\\\\.\\C:",
                     summary="The same, run as administrator: SECTOR reads sector 0 of drive C into a file",
                     shots=[("04-created.png", "SECTOR names the file it wrote"),
                            ("04-review.png", "How the module ended as administrator")])
    return [admin, Scenario(name="sector", module="SECTOR", evidence="sector", input="data.bin",
                     arguments=["--mode", "hex"], steps=steps, checks=checks,
                     summary="Logical drive C, sector 0, one sector, as a standard user on the test desktop",
                     shots=[("01-consent.png", "hiewbie asks for consent to run SECTOR"),
                            ("03-menu.png", "SECTOR's choice of drive kind"),
                            ("03-prompt.png", "Drive, first sector and count"),
                            ("04-review.png", "How the module ended"),
                            ("06-review.png", "A second run, canceled in SECTOR's menu")])]


def final_plans(archives: Path) -> list[Scenario]:
    files = inputs(archives)
    work = Path(os.environ.get("TMPDIR", "/tmp")) / "hiewbie-desktop-symbols"
    files.update(symbol_inputs(work))
    shutil.rmtree(work, ignore_errors=True)
    plans = []
    for make in (where_plans, peverify_plans, verinfox_plans, mapandjump_plans, loadmapex_plans, namespemap_plans,
                 dsymload_plans, hashcalc_plans, undec_plans, die_plans, calcluator_plans, templuator_plans,
                 desktop_plans, pyhiew_plans, elevate_plans, sector_plans):
        plans += make(files)
    return plans


def scenarios(archives: Path) -> list[Scenario]:
    signatures = sniffer_signatures(archives)
    files = inputs(archives)
    found = {name: sniffer_matches(signatures, files[name][0x400:0x500]) for name in
             ("pe.exe", "sniff-vb.exe", "sniff-msvc-dll.exe")}
    sniffer = dict(module="PESniffer", evidence="pe-sniffer", companions=("PESniffer.dll", "Signs.txt"),
                   arguments=["--mode", "decode"])
    shots = [("01-consent.png", "F11 asks for consent before the module runs"),
             ("03-result.png", "PE Sniffer's window with its verdict"),
             ("04-review.png", "The review after the module returns")]
    return explorations() + final_plans(archives) + [
        Scenario(name="pe-sniffer-vb", input="sniff-vb.exe", steps=sniffer_session("sniff-vb.exe"),
                 checks=sniffer_checks("sniff-vb.exe", found["sniff-vb.exe"]),
                 summary="A generated PE whose entry point holds the bytes of one signature", shots=shots,
                 **sniffer),
        Scenario(name="pe-sniffer-msvc-dll", input="sniff-msvc-dll.exe", steps=sniffer_session("sniff-msvc-dll.exe"),
                 checks=sniffer_checks("sniff-msvc-dll.exe", found["sniff-msvc-dll.exe"]),
                 summary="A generated PE whose entry point matches four signatures", shots=shots[1:2], **sniffer),
        Scenario(name="pe-sniffer-unknown", input="pe.exe", steps=sniffer_session("pe.exe"),
                 checks=sniffer_checks("pe.exe", found["pe.exe"]),
                 summary="The generated PE input, whose entry point matches no signature", shots=shots[1:2],
                 **sniffer),
        Scenario(name="pe-sniffer-not-pe", input="data.bin", steps=sniffer_not_pe("data.bin"),
                 checks=not_pe_checks("data.bin"), summary="A file that is not a PE program",
                 shots=[("03-refused.png", "F11 does not run PE Sniffer on a file that is not PE")], **sniffer),
    ]


def explore(file: str, hem: str, then: list[tuple[str, int]], first: int = 3000) -> list[str]:
    """Steps that only look: F11, F5, then keys with a snap after each."""
    steps = begin(file) + open_module(0, hem) + ["keys F5", f"sleep {first}", "snap e1", "shot e1.png"]
    for index, (keys, wait) in enumerate(then, 2):
        steps += [f"keys {keys}", f"sleep {wait}", f"snap e{index}", f"shot e{index}.png"]
    return steps + FINISH


def explore_gui(file: str, hem: str, steps: list[str], row: int = 0) -> list[str]:
    return begin(file) + open_module(row, hem) + ["keys F5"] + steps + FINISH


def explorations() -> list[Scenario]:
    close = [("Esc", 1500), ("Esc", 1000), ("Esc", 1000)]
    plain = dict(checks=[], summary="exploration")
    die = dict(module="DIE", evidence="x-die", folders=(("DetectItEasy.zip", "DIE_Hem/die/", "Hem/die"),),
               app_local=(("MSVCR100.dll", "Hem/die"), ("MSVCP100.dll", "Hem/die")), **plain)
    lua = dict(peers=("SciView", "HiewLua"), companions=("HiewLua.dll", "LuaScripts/CalcLuatorInit.lua"), **plain)
    viewers = dict(app_local=(("MSVCR100.dll", "Hem"),), **plain)
    batch3 = [
        Scenario(name="x-die-zip-slow", input="files.zip", arguments=["--mode", "hex"],
                 steps=begin("files.zip") + open_module(0, "DIE_Hem.hem")
                 + ["keys F5", "wait 90 Result", "snap e1", "shot e1.png", "keys Esc", "sleep 1500", "snap e2"]
                 + FINISH, **die),
        Scenario(name="x-verinfox-none", module="VerInfoX", evidence="x-verinfox", input="pe.exe",
                 arguments=["--mode", "decode"], steps=explore("pe.exe", "verinfox.hem", close), **plain),
        Scenario(name="x-hashcalc-ok", module="HashCalc", evidence="x-gui", input="data.bin",
                 arguments=["--mode", "hex", "--offset", "0x10"],
                 steps=begin("data.bin") + ["keys * Right*15 *", "sleep 500"] + open_module(0, "HashCalc.hem")
                 + ["keys F5", "window 20 select Select Hash Algorithms", "press select 1", "sleep 3000",
                    "list l1.txt", "shot e1.png", "snap e1"] + FINISH, **plain),
        Scenario(name="x-calcluator", module="CalcLuator", evidence="x-lua", input="data.bin",
                 arguments=["--mode", "hex"],
                 steps=explore_gui("data.bin", "CalcLuator.hem",
                                   ["sleep 5000", "list l1.txt", "shot e1.png", "snap e1"]), **lua),
        Scenario(name="x-templuator", module="TempLuator", evidence="x-lua", input="files.zip",
                 arguments=["--mode", "hex"],
                 steps=explore_gui("files.zip", "TempLuator.hem",
                                   ["sleep 5000", "list l1.txt", "shot e1.png", "snap e1"], row=2), **lua),
        Scenario(name="x-entropy", module="Entropy", evidence="x-574", input="entropy.bin",
                 arguments=["--mode", "hex"], companions=("EntropyViewer.dll", "EntropyViewer.cfg"),
                 steps=explore_gui("entropy.bin", "Entropy.hem",
                                   ["sleep 8000", "list l1.txt", "shot e1.png", "snap e1"]), **viewers),
        Scenario(name="x-entropy-small", module="Entropy", evidence="x-574", input="data.bin",
                 arguments=["--mode", "hex"], companions=("EntropyViewer.dll", "EntropyViewer.cfg"),
                 steps=explore_gui("data.bin", "Entropy.hem",
                                   ["sleep 5000", "list l1.txt", "shot e1.png", "snap e1"]), **viewers),
        Scenario(name="x-pinvoker", module="PInvoker", evidence="x-574", input="pinvoke.exe", compile="pinvoke.cs",
                 arguments=["--mode", "hex"], companions=("PInvokerViewer.dll", "PInvokerViewer.cfg"),
                 steps=explore_gui("pinvoke.exe", "PInvoker.hem",
                                   ["sleep 5000", "list l1.txt", "shot e1.png", "snap e1"]), **viewers),
    ]
    return batch3 + [
        Scenario(name="x-where", module="WhereComesFrom", evidence="x-where", input="pe.exe",
                 arguments=["--mode", "decode"], steps=explore("pe.exe", "WhereComesFrom.hem",
                                                               [("Down Down Enter", 2000)] + close), **plain),
        Scenario(name="x-where-long", module="WhereComesFrom", evidence="x-where", input="where-long.exe",
                 arguments=["--mode", "decode"],
                 steps=explore("where-long.exe", "WhereComesFrom.hem", [("End", 800), ("PgUp", 800)] + close),
                 **plain),
        *[Scenario(name=f"x-peverify-{tag}", module="PeVerify", evidence="x-peverify", input=file,
                   arguments=["--mode", "decode"], steps=explore(file, "PeVerify.hem", close), **plain)
          for tag, file in (("zero", "pe.exe"), ("ok", "pe-checksum.exe"), ("bad", "pe-bad-section.exe"))],
        Scenario(name="x-verinfox", module="VerInfoX", evidence="x-verinfox", input="version.exe",
                 arguments=["--mode", "decode"],
                 steps=explore("version.exe", "verinfox.hem", [("Down*16", 800), ("Down*30", 800), ("F5", 1500)]
                               + close), **plain),
        Scenario(name="x-mapjump", module="MapAndJump", evidence="x-mapjump", input="map.bin",
                 arguments=["--mode", "hex"],
                 steps=explore("map.bin", "MapAndJump.hem", [("Right Right Right Down", 1000), ("Enter", 2000)]
                               + close), **plain),
        *[Scenario(name=f"x-{module.lower()}-{tag}", module=module, evidence="x-maps", input="pe.exe",
                   arguments=["--mode", "decode"], extra=((map_file, "pe.map"),),
                   steps=explore("pe.exe", hem, [("Enter", 2500), ("Esc", 1500), ("Esc", 1000), ("Esc", 1000)]),
                   **plain)
          for module, hem in (("LoadMapEx", "LoadMapEx.hem"), ("NamesPeMap", "NamesPeMap.hem"))
          for tag, map_file in (("good", "pe.map"), ("bad", "garbage.map"))],
        Scenario(name="x-dsymload", module="DSymLoad", evidence="x-dsym", input="symbols.exe",
                 arguments=["--mode", "decode"], extra=(("symbols.pdb", "symbols.pdb"),),
                 companions=("mods/DSymLoad.ini",),
                 steps=explore("symbols.exe", "DSymLoad.hem", [("F12", 5000), ("PgDn", 800), ("Esc", 1500),
                                                                ("Esc", 1000), ("Esc", 1000)]), **plain),
        Scenario(name="x-dsymload-nopdb", module="DSymLoad", evidence="x-dsym", input="symbols.exe",
                 arguments=["--mode", "decode"], companions=("mods/DSymLoad.ini",),
                 steps=explore("symbols.exe", "DSymLoad.hem", [("F12", 5000), ("Esc", 1500), ("Esc", 1000),
                                                                ("Esc", 1000)]), **plain),
        Scenario(name="x-hashcalc", module="HashCalc", evidence="x-gui", input="data.bin",
                 arguments=["--mode", "hex", "--offset", "0x10"],
                 steps=begin("data.bin") + ["keys * Right*15 *", "sleep 500", "snap b1", "shot b1.png"]
                 + open_module(0, "HashCalc.hem") + ["keys F5", "sleep 4000", "snap e1", "shot e1.png", "list l1.txt"]
                 + FINISH, **plain),
        Scenario(name="x-undec", module="MSVCUndec", evidence="x-gui", input="undec.bin",
                 arguments=["--mode", "hex", "--offset", "0x40"],
                 steps=explore("undec.bin", "MSVCUndec.hem", []) [:-len(FINISH)]
                 + ["list l1.txt"] + FINISH, **plain),
        *[Scenario(name=f"x-die-{tag}", input=file, arguments=["--mode", "hex"],
                   steps=explore(file, "DIE_Hem.hem", close, first=6000), **die)
          for tag, file in (("zip", "files.zip"), ("pe", "pe.exe"), ("png", "image.png"), ("text", "text.txt"))],
    ]


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def placed(target: str) -> str:
    """Where a companion file goes in a scenario folder: settings that the
    reference kit puts next to the module go to Hem."""
    return "Hem/" + target[len("mods/"):] if target.startswith("mods/") else target


def companion(target: str) -> tuple[str, str]:
    for archive, member, path in reference.EXTRA_FILES:
        if path == target:
            return archive, member
    raise SystemExit(f"no companion file {target}")


def kit(arguments: argparse.Namespace) -> None:
    output: Path = arguments.output
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    with zipfile.ZipFile(arguments.package) as package:
        for member in package.namelist():
            name = member.rsplit("/", 1)[-1]
            if name in ("hiewbie.exe", "hiewbie-hem-host.exe"):
                (output / "bin").mkdir(exist_ok=True)
                (output / "bin" / name).write_bytes(package.read(member))
    if not (output / "bin" / "hiewbie-hem-host.exe").is_file():
        raise SystemExit(f"{arguments.package} has no hiewbie.exe and hiewbie-hem-host.exe")
    files = inputs(arguments.archives)
    files.update(symbol_inputs(output / "build"))
    (output / "inputs").mkdir()
    for name, data in files.items():
        (output / "inputs" / name).write_bytes(data)
    plan = []
    for scenario in scenarios(arguments.archives):
        if arguments.only and scenario.name not in arguments.only:
            continue
        folder = output / "scenarios" / scenario.name
        (folder / "Hem").mkdir(parents=True)
        for module in (scenario.module, *scenario.peers):
            archive, member, name = module_entry(module)
            (folder / "Hem" / name).write_bytes(archive_bytes(arguments.archives, archive, member))
        for archive, prefix, target in scenario.folders:
            archive_folder(arguments.archives, archive, prefix, folder / target)
        for archive, member, target in scenario.members:
            (folder / target).parent.mkdir(parents=True, exist_ok=True)
            (folder / target).write_bytes(archive_bytes(arguments.archives, archive, member))
        if scenario.python:
            (output / "rt").mkdir(exist_ok=True)
            data = (arguments.archives / scenario.python).read_bytes()
            if sha256(data) != reference.RUNTIMES[scenario.python][1]:
                raise SystemExit(f"{scenario.python} does not match its pinned SHA-256")
            (output / "rt" / scenario.python).write_bytes(data)
        for name, target in scenario.app_local:
            (folder / target / name).write_bytes(runtime_dll(arguments.archives, output / "build", name))
        for target in scenario.companions:
            archive, member = companion(target)
            (folder / placed(target)).parent.mkdir(parents=True, exist_ok=True)
            (folder / placed(target)).write_bytes(reference.extract(arguments.archives, archive, member))
        (folder / "drive.txt").write_text("\r\n".join(scenario.steps) + "\r\n", encoding="utf-8")
        plan.append({"name": scenario.name, "input": scenario.input, "arguments": scenario.arguments,
                     "extra": [{"input": source, "name": name} for source, name in scenario.extra],
                     "compile": scenario.compile, "python": scenario.python, "raw_read": scenario.raw_read})
    shutil.rmtree(output / "build")
    (output / "plan.json").write_text(json.dumps(plan, indent=1) + "\n")
    shutil.copyfile(DRIVER, output / DRIVER.name)
    shutil.copyfile(RUNNER, output / "run.ps1")
    print(output)


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8-sig", errors="replace") if path.is_file() else ""


def evaluate(scenario: Scenario, out: Path, kit_inputs: dict[str, bytes]) -> list[dict]:
    log = read_text(out / "drive.log")
    after = json.loads(read_text(out / "after.json") or "{}")
    results = []
    for check in scenario.checks:
        if check.kind == "any":
            screen = read_text(out / f"{check.where}.screen.txt")
            seen = [text for text in check.text.split("|") if text in screen]
            passed = bool(seen)
            observed = seen[0] if seen else ("missing snap" if not screen else "none seen")
        elif check.kind in ("screen", "absent"):
            screen = read_text(out / f"{check.where}.screen.txt")
            passed = bool(screen) and ((check.text in screen) == (check.kind == "screen"))
            observed = "missing snap" if not screen else ("seen" if check.text in screen else "not seen")
        elif check.kind == "log":
            passed = check.text in log
            observed = "in the log" if passed else "not in the log"
        elif check.kind == "controls":
            dump = read_text(out / check.where)
            passed = check.text in dump
            observed = "seen" if passed else "not seen"
        elif check.kind == "names":
            # A demangled name, compared without spaces: UnDecorateSymbolName
            # writes "(void)const " where llvm-undname writes "(void) const".
            wanted = "".join(check.text.split())
            found = [line.split("\t")[-1] for line in read_text(out / check.where).splitlines()
                     if "".join(line.split("\t")[-1].split()) == wanted]
            passed = bool(found)
            observed = found[0] if found else "not seen"
        elif check.kind == "header":
            screen = read_text(out / f"{check.where}.screen.txt")
            header = screen.splitlines()[0] if screen else ""
            passed = check.text in header
            observed = header.strip() or "missing snap"
        elif check.kind == "near":
            # A number after a label, within a tolerance.
            label, value, tolerance = check.text.split("|")
            found = re.search(re.escape(label) + r"\s*(-?[0-9.]+)", read_text(out / f"{check.where}.screen.txt"))
            observed = found.group(1) if found else "not seen"
            passed = bool(found) and abs(float(found.group(1)) - float(value)) <= float(tolerance)
        elif check.kind == "strip":
            observed, passed = strip_levels(out / check.where, [int(v) for v in check.text.split(",")])
        elif check.kind == "unchanged":
            # A compiled input has its hash from before the run on Windows.
            expected = (sha256(kit_inputs[check.where]) if check.where in kit_inputs
                        else after.get("input_sha256_before", ""))
            observed = after.get("input_sha256", "")
            passed = bool(expected) and observed == expected
        elif check.kind == "nothing_written":
            written = after.get("written") or []
            passed = not written
            observed = ", ".join(entry["file"] for entry in written) if written else "no file"
        elif check.kind == "sector_file":
            # The module's file holds what an independent read of the same
            # device gave: the first sector, or the first 4096 bytes.
            raw = after.get("raw_reference") or {}
            found = [entry for entry in after.get("written") or [] if entry["file"].startswith(check.text)]
            entry = found[0] if len(found) == 1 else None
            expected_hash = raw.get({512: "sha256_512", 4096: "sha256_4096"}.get(entry["size"] if entry else 0, ""))
            passed = bool(entry and expected_hash and entry["sha256"] == expected_hash)
            observed = (f"{entry['file']}, {entry['size']} bytes, SHA-256 {entry['sha256']}" if entry
                        else ", ".join(e["file"] for e in after.get("written") or []) or "no file")
            if not raw or raw.get("error"):
                observed += f"; the reference read failed: {raw.get('error', 'not made')}"
        elif check.kind == "boot_sector":
            found = [entry for entry in after.get("written") or [] if entry["file"].startswith(check.text)]
            head, tail = (found[0].get("head", ""), found[0].get("tail", "")) if found else ("", "")
            oem = bytes.fromhex(head[6:22]).decode("latin-1") if len(head) >= 22 else ""
            passed = oem == "NTFS    " and tail == "55aa"
            observed = f"OEM ID {oem!r}, ends with {tail or 'nothing'}"
        else:
            raise SystemExit(f"unknown check {check.kind}")
        if check.kind == "near":
            label, value, tolerance = check.text.split("|")
            shown = f"{label} {value} ± {tolerance}"
        elif check.kind == "unchanged":
            shown = expected
        elif check.kind == "nothing_written":
            shown = "no file"
        elif check.kind == "sector_file":
            raw = after.get("raw_reference") or {}
            shown = f"{check.text}*, the same bytes as a read of {raw.get('device', 'the device')}"
        elif check.kind == "boot_sector":
            shown = "OEM ID 'NTFS    ', ends with 55aa"
        else:
            shown = check.text
        results.append({"kind": check.kind, "where": check.where, "expected": shown, "why": check.why,
                        "observed": observed, "passed": passed})
    return results


def strip_levels(photo: Path, expected: list[int]) -> tuple[str, bool]:
    """Reads the gray strip at the bottom of EntropyAnalyzer's window. Its
    gradient has one stop per block, at the block's left edge."""
    from PIL import Image

    if not photo.is_file():
        return "missing photo", False
    image = Image.open(photo).convert("RGB")
    width, height = image.size
    middle = width // 2
    dark = [y for y in range(height // 2, height) if sum(image.getpixel((middle, y))) < 30]
    for top, bottom in zip(dark, dark[1:]):
        inner = image.getpixel((middle, (top + bottom) // 2))
        if 15 <= bottom - top <= 60 and inner[0] == inner[1] == inner[2]:
            break
    else:
        return "no strip found", False
    row = [sum(image.getpixel((x, top))) < 30 for x in range(width)]
    runs, start = [], None
    for x, black in enumerate(row + [False]):
        if black and start is None:
            start = x
        elif not black and start is not None:
            runs.append((start, x - 1))
            start = None
    left, right = max(runs, key=lambda run: run[1] - run[0])
    y = (top + bottom) // 2
    span = right - left - 1
    seen = []
    for index, level in enumerate(expected):
        # The stop's pixel, or a neighbor when its position rounds the other way.
        stop = left + 1 + round(index * span / len(expected))
        values = [image.getpixel((x, y))[0] for x in (stop - 1, stop, stop + 1) if left < x < right]
        seen.append(min(values, key=lambda value: abs(value - level)))
    passed = all(abs(a - b) <= 2 for a, b in zip(seen, expected))
    return ",".join(map(str, seen)), passed


def frames_to_gif(folder: Path, target: Path) -> dict:
    """A GIF of the recorded frames, each shown until the next appeared;
    pauses longer than LONGEST_PAUSE are shortened to it."""
    from PIL import Image

    index = folder / "frames.txt"
    entries = [line.split() for line in read_text(index).splitlines() if line.strip()]
    frames = [(int(time), name) for time, name in entries]
    if len(frames) < 2:
        return {"frames": 0}
    pictures, durations = [], []
    for (time, name), (next_time, _) in zip(frames, frames[1:]):
        if name == "end":
            break
        picture = Image.open(folder / name).convert("RGB")
        pictures.append(picture)
        durations.append(max(100, min(next_time - time, LONGEST_PAUSE)))
    width = max(p.width for p in pictures)
    height = max(p.height for p in pictures)
    canvas = []
    for picture in pictures:
        frame = Image.new("RGB", (width, height), (32, 32, 32))
        frame.paste(picture, (0, 0))
        canvas.append(frame.quantize(colors=64, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE))
    canvas[0].save(target, save_all=True, append_images=canvas[1:], duration=durations, loop=0, optimize=True,
                   disposal=1)
    return {"frames": len(canvas), "milliseconds": sum(durations), "recorded_milliseconds":
            frames[-1][0] - frames[0][0]}


def reduce(arguments: argparse.Namespace) -> None:
    kit_folder: Path = arguments.kit
    outputs: Path = arguments.outputs
    system = json.loads(read_text(outputs / "system.json"))
    programs = {name: sha256((kit_folder / "bin" / name).read_bytes())
                for name in ("hiewbie.exe", "hiewbie-hem-host.exe")}
    kit_inputs = {path.name: path.read_bytes() for path in (kit_folder / "inputs").iterdir()}
    grouped: dict[str, list[Scenario]] = {}
    for scenario in scenarios(arguments.archives):
        if arguments.only and scenario.name not in arguments.only:
            continue
        grouped.setdefault(scenario.evidence, []).append(scenario)
    for evidence, members in grouped.items():
        target = arguments.evidence / evidence
        target.mkdir(parents=True, exist_ok=True)
        records = []
        for scenario in members:
            out = outputs / scenario.name
            checks = evaluate(scenario, out, kit_inputs)
            gif = {}
            # One screencast for each module: its main scenario's.
            if scenario is members[0] and (out / "frames" / "frames.txt").is_file():
                gif = frames_to_gif(out / "frames", target / f"{scenario.name}.gif")
            shots = []
            for file, caption in scenario.shots:
                if (out / file).is_file():
                    shutil.copyfile(out / file, target / f"{scenario.name}-{file}")
                    shots.append({"file": f"{scenario.name}-{file}", "caption": caption})
            archive, _, module_file = module_entry(scenario.module)
            archive_url, archive_sha256, taken_from = archive_info(archive)
            folder = kit_folder / "scenarios" / scenario.name
            after = json.loads(read_text(out / "after.json") or "{}")
            if scenario.input in kit_inputs:
                input_record = {"file": scenario.input, "sha256": sha256(kit_inputs[scenario.input]),
                                "size": len(kit_inputs[scenario.input])}
            else:
                input_record = {"file": scenario.input, "sha256": after.get("input_sha256_before"),
                                "compiled_from": {"file": scenario.compile,
                                                  "sha256": sha256(kit_inputs[scenario.compile])}}
            input_record["generator"] = INPUT_NOTES[scenario.input]
            records.append({
                "name": scenario.name,
                "summary": scenario.summary,
                "status": "passed" if checks and all(c["passed"] for c in checks) else "failed",
                "module": {"name": scenario.module, "file": module_file, "archive": archive,
                           "archive_url": archive_url, "archive_sha256": archive_sha256,
                           **({"taken_from": taken_from} if taken_from != archive_url else {}),
                           "sha256": sha256((folder / "Hem" / module_file).read_bytes())},
                "peers": [{"name": peer, "file": module_entry(peer)[2], "archive": module_entry(peer)[0],
                           "sha256": sha256((folder / "Hem" / module_entry(peer)[2]).read_bytes())}
                          for peer in scenario.peers],
                "folders": [{"archive": archive_name, "member_prefix": prefix, "folder": target}
                            for archive_name, prefix, target in scenario.folders],
                "runtime": [{"file": f"{target}/{dll}", "installer": RUNTIME_DLLS[dll][0],
                             "installer_url": reference.RUNTIMES[RUNTIME_DLLS[dll][0]][0],
                             "installer_sha256": reference.RUNTIMES[RUNTIME_DLLS[dll][0]][1],
                             "member": RUNTIME_DLLS[dll][1], "sha256": RUNTIME_DLLS[dll][2]}
                            for dll, target in scenario.app_local],
                "companions": [{"file": placed(name), "sha256": sha256((folder / placed(name)).read_bytes())}
                               for name in scenario.companions],
                "python": scenario.python or None,
                "elevated": after.get("elevated"),
                "raw_reference": after.get("raw_reference"),
                "input": input_record,
                "extra_files": [{"file": name, "from": source, "sha256": sha256(kit_inputs[source]),
                                 "generator": INPUT_NOTES[source]} for source, name in scenario.extra],
                "command": ["hiewbie.exe", *scenario.arguments, scenario.input],
                "steps": scenario.steps,
                "checks": checks,
                "driver_log": read_text(out / "drive.log").splitlines(),
                "screens": {path.name[:-len(".screen.txt")]: read_text(path).splitlines()
                            for path in sorted(out.glob("*.screen.txt"))},
                "screencast": {"file": f"{scenario.name}.gif", **gif} if gif.get("frames") else None,
                "screenshots": shots,
            })
        record = {
            "schema_version": 1,
            "purpose": "F11 qualification of an original HEM module on an interactive Windows desktop",
            "source_commit": arguments.commit,
            "reproduction": "scripts/hem_desktop_qualification.py kit, run.ps1 on the desktop, then reduce",
            "host": system,
            "editor": {"hiewbie.exe": programs["hiewbie.exe"], "hiewbie-hem-host.exe": programs["hiewbie-hem-host.exe"],
                       "console": f"{COLUMNS}x{ROWS}"},
            "scenarios": records,
        }
        if evidence in STATUS_NOTES:
            record = {"status": LEDGER_STATUS.get(evidence), "status_note": STATUS_NOTES[evidence], **record}
        (target / "result.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
        (target / "README.md").write_text(report(evidence, record))
        print(target, [(r["name"], r["status"]) for r in records])
    ledger(arguments.evidence)


# What the reports say about each module: issue, title, the workflow in
# words and what the runs showed beyond the checks.
MODULES_INFO = {
    "pe-sniffer": (845, "PE Sniffer 1.04",
                   "F11 runs PE Sniffer on the open PE. It reads its 638 signatures from Signs.txt, calls "
                   "PESniffer.dll and shows a window with the verdict, the number of matches and the signature "
                   "count. Escape returns to the review. The catalog cuts long outcome notes at 58 characters; "
                   "[#876](https://github.com/stokaro/hiewbie/issues/876) tracks that."),
    "loadmapex": (846, "LoadMapEx 1.00",
                  "F11 runs LoadMapEx on pe.exe. It takes pe.map next to the file, asks for the kind of map file "
                  "and reports that it parsed it. The names show in the code at once; F4 in the review keeps "
                  "them."),
    "wherecomesfrom": (847, "WhereComesFrom 2.02",
                       "F11 runs WhereComesFrom on pe.exe. It lists every place that refers to an address of the "
                       "file. Enter on a row moves the cursor to that place; Escape leaves it where it was."),
    "sector": (862, "SECTOR.HEM 1.00 (dosprog 0.000a)",
               "SECTOR reads sectors of a physical or logical drive into a file. F11 runs it after consent; "
               "it offers PhisicalDrive or LogicalDrive and then asks for the drive, the first sector and the "
               "count. Both runs chose LogicalDrive, drive C, sector 0 and one sector, on a disposable test "
               "machine, which the owner allowed. As administrator, SECTOR wrote the sector to a file that "
               "matches an independent read of the drive byte for byte. As a standard user, Windows refused "
               "to open the drive and SECTOR reported its own error. hiewbie gives no warning about raw disk "
               "access and runs the module with the user's rights."),
    "mapandjump": (857, "Map and Jump 1.00",
                   "F11 runs Map and Jump. It shows the file as a map of 64-byte blocks; the arrows choose a "
                   "block and Enter moves the cursor to its first byte."),
    "peverify": (848, "PE Verify 0.43",
                 "F11 runs PE Verify on the open PE. It shows a window with what it finds wrong in the headers "
                 "and sections, or an empty window when it finds nothing."),
    "verinfox": (849, "VerInfoX 1.00 (VERSIONINFO Resource Viewer, Extended Version)",
                 "F11 runs VerInfoX on a PE. It shows the version resource as a resource script; F5 in its "
                 "window moves the cursor to the resource data. The window shows 17 of its lines at 80x25, as "
                 "in HIEW 8.63; End scrolls to the VarFileInfo block "
                 "([#877](https://github.com/stokaro/hiewbie/issues/877))."),
    "namespemap": (850, "Names PE (map) 1.30",
                   "F11 runs NamesPeMap on pe.exe. It asks for the map file, offering pe.map next to the file, "
                   "and reports what it could not use. The names show in the code at once; F4 in the review "
                   "keeps them."),
    "dsymload": (851, "DSymLoad 1.05",
                 "F11 runs DSymLoad on a program built with clang and lld-link. Its options window comes first; "
                 "F12 loads the symbols of the PDB next to the program through Windows' dbghelp.dll. The names "
                 "show in the code at once; F4 in the review keeps them."),
    "hashcalc": (852, "HashCalc 1.00",
                 "A block is marked first. F11 runs HashCalc, which asks for the algorithms in a dialog; OK "
                 "shows the hashes of the block in a second window."),
    "msvc-demangler": (853, "MSVC Demangler/Undecorator 1.00",
                       "F11 runs the demangler with the cursor on a decorated name. Its dialog shows the name and "
                       "what it means."),
    "calcluator": (854, "CalcLuator 1.02 (with SciView 1.02 and HiewLua 1.02)",
                   "F11 runs CalcLuator. It asks hiewbie for SciView and HiewLua, which hiewbie loads as peers "
                   "after consent. SciView opens an editor window; F5 there runs the Lua text through HiewLua."),
    "templuator": (858, "TempLuator 1.03 (with SciView 1.02 and HiewLua 1.02)",
                   "F11 runs TempLuator on a ZIP. After consent to its two peers it lists its templates; the ZIP "
                   "template parses the file and SciView shows the result."),
    "detect-it-easy": (856, "Detect It Easy HEM 1.0",
                       "F11 runs DIE_Hem.hem, which starts die\\diec.exe on the open file, waits for its output "
                       "and shows it in a window."),
    "elevate": (861, "Elevate 1.03",
                "F11 runs Elevate, which asks Windows to start the editor again as administrator with HIEW's /O "
                "option for the mode and offset. The desktop's user is a standard user, so Windows asks for an "
                "administrator's credentials; the prompt was denied, as the issue requires. Elevate shows no "
                "message of its own about the denial and returns; with nothing to review, hiewbie notes "
                "\"Elevate: completed; the document is unchanged\" in the status line, and no other copy of "
                "the editor starts."),
    "pyhiew": (860, "pyhiew 0.30 (Python Hiew 0.01) and 0.5.1 (Python Hiew 0.05)",
               "F11 runs pyhiew. Python starts in the helper and pyhiew's script browser lists the scripts of its "
               "folder; Enter runs one. Each run has pyhiew's own runtime files (hiew.py, init.py and "
               "scriptbrowser.py) and one script written for the qualification; none of pyhiew's sample scripts "
               "run. Python 2 comes from its MSI through an administrative install (`msiexec /a`) with "
               "`PYTHONHOME` set to it, Python 3 from the embeddable package next to `hiewbie.exe`. "
               "`PYTHONDONTWRITEBYTECODE` is set so that Python's bytecode cache stays out of the list of "
               "written files."),
    "entropy-analyzer": (574, "EntropyAnalyzer 1.02",
                         "F11 runs EntropyAnalyzer, which opens its .NET viewer over the console: a graph of the "
                         "entropy and a gray strip of the same values. A double click goes to that place of the "
                         "file."),
    "pinvoke-viewer": (574, "PInvoker 1.00",
                       "F11 runs PInvoker on a .NET program. It warns that it will load the program for "
                       "reflection; Yes opens its viewer with the program's P/Invoke entries, No ends it."),
}
# The providers that the issues qualify through their clients.
PROVIDERS = {
    "sciview": (855, "SciView 1.02", "calcluator",
                "SciView is the editor window of CalcLuator and the result window of TempLuator."),
    "hiewlua": (859, "HiewLua 1.02", "calcluator",
                "HiewLua runs the Lua text of CalcLuator and the templates of TempLuator."),
}


def screen_block(lines: list[str]) -> str:
    return "```text\n" + "\n".join(line.rstrip() for line in lines) + "\n```\n"


def report(evidence: str, record: dict) -> str:
    issue, title, workflow = MODULES_INFO.get(evidence, (0, evidence, ""))
    host = record["host"]
    passed = all(s["status"] == "passed" for s in record["scenarios"])
    first = record["scenarios"][0]
    module = first["module"]
    count = (f"{sum(s['status'] == 'passed' for s in record['scenarios'])} of {len(record['scenarios'])} "
             "scenarios passed their checks")
    word = LEDGER_STATUS.get(evidence) or ("passed" if passed else "failed")
    status = (f"Status: **{word}**: {count}. The module was executed from F11 "
              "in hiewbie on an interactive desktop, and the checks compare what it showed with values "
              "computed from the generated inputs.")
    if evidence in STATUS_NOTES:
        status += " " + STATUS_NOTES[evidence]
    lines = [f"# {title} on a Windows desktop", "",
             f"Issue [#{issue}](https://github.com/stokaro/hiewbie/issues/{issue}). {status}", "", workflow, "",
             "| | |", "| --- | --- |",
             f"| Module | `{module['file']}`, SHA-256 `{module['sha256']}` |",
             f"| Archive | [{module['archive']}]({module['archive_url']}), SHA-256 `{module['archive_sha256']}` |"]
    if module.get("taken_from"):
        lines.append(f"| Taken from | {module['taken_from']} (the official URL serves an empty file; see below) |")
    for peer in first["peers"]:
        lines.append(f"| Peer | `{peer['file']}` from {peer['archive']}, SHA-256 `{peer['sha256']}` |")
    for item in first["companions"]:
        lines.append(f"| Companion | `{item['file']}`, SHA-256 `{item['sha256']}` |")
    for folder in first["folders"]:
        lines.append(f"| Folder | `{folder['folder']}` from `{folder['member_prefix']}` of {folder['archive']} |")
    for runtime in first["runtime"]:
        lines.append(f"| Runtime | `{runtime['file']}` from [{runtime['installer']}]({runtime['installer_url']}) "
                     f"(`{runtime['member']}`), SHA-256 `{runtime['sha256']}` |")
    if first.get("python"):
        lines.append(f"| Python | {first['python']} |")
    editor = record["editor"]
    lines += [f"| hiewbie | source `{record['source_commit']}`; `hiewbie.exe` SHA-256 `{editor['hiewbie.exe']}`; "
              f"`hiewbie-hem-host.exe` SHA-256 `{editor['hiewbie-hem-host.exe']}` |",
              f"| Windows | {host.get('edition')} {host.get('display_version')}, build {host.get('build')}, "
              f"{host.get('architecture')}; .NET Framework release {host.get('dotnet_framework_release')}; "
              f"a standard user, not elevated; screen {host.get('screen')} |",
              f"| Console | {editor['console']} characters, a console window of its own |", ""]
    if evidence == "sector":
        lines += ["The [Windows helper reference](../../windows-helper-reference.json) ran SECTOR once in a Hyper-V "
                  "isolated Windows container, not on a desktop (scenario `sector-logical`). Its menu offered "
                  "`PhisicalDrive` and `LogicalDrive`; with `LogicalDrive`, drive C, sector 0 and one sector, the "
                  "module returned -1, and the helper noted that data execution prevention was off because the "
                  "module is not marked compatible with it. SECTOR also keeps its last answers in `sector.ini` "
                  "next to the editor; the administrator run wrote that file as well.", ""]
    if evidence == "elevate":
        lines += ["An earlier run on the same desktop, at 13:41 on 2026-12-17, was not denied: an administrator's "
                  "credentials were entered in both prompts. Windows then started two copies of `hiewbie.exe` "
                  "from the scenario folder with administrator rights (the standard user could read neither "
                  "their path nor their command line), Elevate returned and hiewbie reported \"Elevate: "
                  "completed; the document is unchanged\". The copies were closed by hand. That run is not "
                  "the qualified scenario; the scenario below denies both prompts, as the issue requires.", ""]
    if evidence == "detect-it-easy":
        lines += ["The official archive URL answered with an empty body on 2026-12-17. The Internet Archive holds "
                  "captures of it from 2015 to 2025 that share one SHA-1 digest; the copy used here matches it, "
                  "and the project owner accepted it as the source. The project keeps it in its private mirror. "
                  "DIE prints Shannon entropy plus log2(e)/size, because it starts its sum at 1/ln 2; the "
                  "expected values below follow that.", ""]
    for scenario in record["scenarios"]:
        lines += [f"## {scenario['name']}: {scenario['status']}", "", scenario["summary"] + ".", ""]
        if scenario.get("elevated"):
            lines += ["This scenario ran as administrator: the runner, the editor and the helper were started "
                      "from a PowerShell window that the desktop's owner opened as administrator.", ""]
        raw = scenario.get("raw_reference")
        if raw and not raw.get("error"):
            lines += [f"After the run, the runner read the first {raw['read']} bytes of `{raw['device']}` itself: "
                      f"SHA-256 `{raw['sha256_512']}` for the first 512. The sector's bytes are not part of "
                      "this record.", ""]
        item = scenario["input"]
        source = (f"compiled on the desktop from `{item['compiled_from']['file']}`" if "compiled_from" in item
                  else f"{item.get('size')} bytes")
        lines += [f"Input `{item['file']}` ({source}, SHA-256 `{item['sha256']}`): {item['generator']}.",
                  f"Command: `{' '.join(scenario['command'])}`.", ""]
        for extra in scenario["extra_files"]:
            lines.append(f"Next to it: `{extra['file']}` ({extra['generator']}, SHA-256 `{extra['sha256']}`).")
        if scenario["extra_files"]:
            lines.append("")
        lines += ["| Check | Expected | Observed | |", "| --- | --- | --- | --- |"]
        for check in scenario["checks"]:
            where = check["where"] or "driver log"
            expected = (check["expected"] or "").replace("|", "\\|")
            observed = str(check["observed"]).replace("|", "\\|")
            lines.append(f"| {check['why']} ({where}) | `{expected}` | `{observed[:120]}` | "
                         f"{'pass' if check['passed'] else '**fail**'} |")
        lines.append("")
        for snap in ("03-result", "03-moved", "03-end"):
            if snap in scenario["screens"]:
                lines += [f"Screen `{snap}`:", "", screen_block(scenario["screens"][snap])]
                break
        for shot in scenario["screenshots"]:
            lines += [f"![{shot['caption']}]({shot['file']})", "", f"*{shot['caption']}.*", ""]
        if scenario.get("screencast"):
            cast = scenario["screencast"]
            lines += [f"Screencast of the whole session ({cast['frames']} frames, {cast['milliseconds'] / 1000:.1f} "
                      "s; pauses are shortened to 1.5 s):", "", f"![Screencast]({cast['file']})", ""]
    lines += ["## Reproduce", "",
              "The modules, runtimes and third-party files are not in the repository. With the pinned archives "
              "in one folder and a Windows x64 package of hiewbie:", "", "```sh",
              "python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \\",
              "    --archives ARCHIVES --output KIT", "```", "",
              "Copy `KIT` to `C:\\probe` on the desktop and run "
              "`powershell -NoProfile -ExecutionPolicy Bypass -File C:\\probe\\run.ps1`, then bring back "
              "`C:\\probe\\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, "
              "the driver's log and each screen.", ""]
    return "\n".join(lines)


def ledger(evidence_root: Path) -> None:
    rows = []
    for path in sorted(evidence_root.glob("*/result.json")):
        record = json.loads(path.read_text())
        evidence = path.parent.name
        issue, title, _ = MODULES_INFO.get(evidence, (0, evidence, ""))
        scenarios = record["scenarios"]
        status = record.get("status") or ("passed" if all(s["status"] == "passed" for s in scenarios) else "failed")
        count = f"{sum(s['status'] == 'passed' for s in scenarios)} of {len(scenarios)}"
        rows.append((issue, title, status, count, f"[{evidence}]({evidence}/README.md)"))
        if evidence == "calcluator":
            for name, (p_issue, p_title, _, why) in PROVIDERS.items():
                rows.append((p_issue, p_title, f"{status}, through CalcLuator and TempLuator", "",
                             "[calcluator](calcluator/README.md), [templuator](templuator/README.md)"))
    rows.sort(key=lambda row: (row[0], row[1]))
    lines = ["# Windows qualification of original HEM modules", "",
             "Original HEM modules run from F11 in hiewbie on an interactive Windows desktop, in a console "
             "window of hiewbie's own, as a user would run them. Each module's folder has a report, a "
             "machine-readable `result.json`, screenshots and a screencast. The runs and the reports come from "
             "[`hem_desktop_qualification.py`](../../../../scripts/hem_desktop_qualification.py); the "
             "[console driver](../../../../scripts/hem_console_driver.cs) presses the keys, reads the console "
             "and photographs the module's windows.", "",
             "Status words: **passed** means the module was executed and every check against values computed "
             "from the generated inputs held; **failed** means at least one did not; **blocked** means the "
             "module could not be run for a reason outside hiewbie; **explicitly excluded** means the "
             "qualification does not run it by decision. Load-only results are not counted as passes.", "",
             "| Issue | Module | Status | Scenarios passed | Report |", "| --- | --- | --- | --- | --- |"]
    for issue, title, status, count, link in rows:
        lines.append(f"| [#{issue}](https://github.com/stokaro/hiewbie/issues/{issue}) | {title} | {status} | "
                     f"{count} | {link} |")
    lines += ["", "Every run uses fresh configuration folders, so each module asks for consent. Escape in the "
              "consent dialog is the cancellation that every main scenario checks; the main scenarios also run "
              "the module a second time in the same session and check that keys work afterward.", ""]
    (evidence_root / "README.md").write_text("\n".join(lines))
    print(evidence_root / "README.md")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    making = commands.add_parser("kit")
    making.add_argument("--package", type=Path, required=True)
    making.add_argument("--archives", type=Path, required=True)
    making.add_argument("--output", type=Path, required=True)
    making.add_argument("--only", nargs="*")
    reducing = commands.add_parser("reduce")
    reducing.add_argument("--kit", type=Path, required=True)
    reducing.add_argument("--archives", type=Path, required=True)
    reducing.add_argument("--outputs", type=Path, required=True)
    reducing.add_argument("--commit", required=True)
    reducing.add_argument("--evidence", type=Path, required=True)
    reducing.add_argument("--only", nargs="*")
    listing = commands.add_parser("ledger")
    listing.add_argument("--evidence", type=Path, required=True)
    arguments = parser.parse_args()
    if arguments.command == "ledger":
        ledger(arguments.evidence)
        return
    {"kit": kit, "reduce": reduce}[arguments.command](arguments)


if __name__ == "__main__":
    main()
