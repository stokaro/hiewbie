#!/usr/bin/env python3
"""Reference run of public HEM modules through the 32-bit Windows helper.

The modules are third-party files that the repository does not redistribute.
`kit` checks the downloaded archives by SHA-256, extracts the modules and
writes a directory with the Windows editor, the helper, generated inputs and
`run.cmd`. Copy that directory to `C:\\probe` on Windows x64, run `run.cmd`,
and copy `C:\\probe\\out` back. `reduce` turns the outputs into one JSON record.

With `--runtimes DIR`, the kit also installs the runtimes some modules need,
from the official installers in DIR, and runs the scenarios that need them.
Use a fresh container for it: the installers change the system.

    hem_windows_reference.py kit --archives DIR --target TARGET_DIR --output KIT [--runtimes DIR]
    hem_windows_reference.py reduce --kit KIT --outputs OUT --commit SHA --record FILE
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import zlib
import zipfile
from pathlib import Path

ARCHIVES = {
    "XorBlock.zip": ("https://www.hiew.ru/files/XorBlock.zip",
                     "de07497910d3cac2687b15864392369928095608c21bba1d09c53f271ae3bced"),
    "PeEntryPointHere105.zip": ("https://www.hiew.ru/files/PeEntryPointHere105.zip",
                                "d823be6a639e3149def16354e371e91f8645d7e2d8e5a495c77fa9f416d097b9"),
    "HemSdk054.zip": ("https://www.hiew.ru/files/HemSdk054.zip",
                      "749900ef350477d444a5afb47e576570d7e5e2478cabc8a0798f60465cc113bc"),
    "hem-hashes_v2.00.zip": ("https://github.com/merces/hem-hashes/releases/download/v2.00/hem-hashes_v2.00.zip",
                             "4180bcb2231b04340b3a7ce643425444b31082916008f5d1da170e7cbf62d9ae"),
    "hem-copyas-v2.00.zip": ("https://github.com/merces/hem-copyas/releases/download/v2.00/hem-copyas-v2.00.zip",
                             "5e0f78246deb62a016c821845edd877d91d7a925fa6e28d1627a34778aec89ed"),
    "kiewtai-0.5.zip": ("https://github.com/taviso/kiewtai/releases/download/v0.5/kiewtai-0.5.zip",
                        "2a872490bbfbe3baa7c2614e1bf85d6a767b9e8fa90cd1d64411ee1e6bc122dd"),
    "Elevate103.zip": ("https://www.hiew.ru/files/Elevate103.zip",
                       "a5938a827bef5993a99de0cfae51854449872a689730eee6d4980c15aa6b5554"),
    "HiewLua102.zip": ("https://www.hiew.ru/files/HiewLua102.zip",
                       "ce902c9be41ea4e9e0e845292506461bfe3b53e2ddf6dc29e4585e615042e045"),
    "CalcLuator102.zip": ("https://www.hiew.ru/files/CalcLuator102.zip",
                          "5090fe8217e712c2cfcb78fdd98f2bbbfb345808949a6d868c43e6cb1197008f"),
    "SciView102.zip": ("https://www.hiew.ru/files/SciView102.zip",
                       "a89f5e347ed5e39126f5aa3d000bed53db125d5965c030ded7b3d2ec806c21b2"),
    "EntropyAnalyzer102.zip": ("https://www.hiew.ru/files/EntropyAnalyzer102.zip",
                               "6ab6951c66cc2abd1f20ef965ed6ef9951c28660cbcfecf7d7a0f73254591cb0"),
    "PInvoker100.zip": ("https://www.hiew.ru/files/PInvoker100.zip",
                        "8be8e96ed36aef127a4627a27b4f21a88e91e65aa1b81ef450c996b1c7200e00"),
    "pyhiew030.zip": ("https://www.hiew.ru/files/pyhiew030.zip",
                      "39eac30142872470e3601498caf9f7ef78b6cccf00f36e4b594afbaf99ed7686"),
    "PeVerify043.zip": ("https://www.hiew.ru/files/PeVerify043.zip",
                        "c5264cbf372fcc4048d87bd19b6178038130caa4a79f9b44107b29febb60fbb3"),
    "NamesPeMap130.zip": ("https://www.hiew.ru/files/NamesPeMap130.zip",
                          "a8d38166b0839884066e6816128628d2326dbd527dffec60d923e3addb0da0a9"),
    "WhereComesFrom202.zip": ("https://www.hiew.ru/files/WhereComesFrom202.zip",
                              "919f47b89a6df40c3aee71ba3cb25a7b99a3f9288449944747afb5b1862f7983"),
    "PESniffer102.zip": ("https://www.hiew.ru/files/PESniffer102.zip",
                         "149551cdcd9c75e789c68cc16baaeb50603faa2bd8c687bce4d25bc33b8e189c"),
    "LoadMapEx100.zip": ("https://www.hiew.ru/files/LoadMapEx100.zip",
                         "5e1a564282bedbfe42b47df838098a34ef249a4cca454dc1531e0203e5e53575"),
    "CheckSumAdjust133.zip": ("https://www.hiew.ru/files/CheckSumAdjust133.zip",
                              "54afa4a7cd8446bf4bb79ac2643776f6aa397704e7e377d69bad8c51a9a074ac"),
}

# Installers of runtimes that modules need: file, (URL, SHA-256, what it is).
RUNTIMES = {
    "vcredist_x86.exe": ("https://download.microsoft.com/download/C/6/D/C6D0FD4E-9E53-4897-9B91-836EBA2AACD3/vcredist_x86.exe",
                         "19c6d6e24901177d73528a28b0f13563ae5674b81f93cf466673ccc4c38ce828",
                         "Visual C++ 2010 SP1 runtime (x86), for EntropyAnalyzer and PInvoker"),
    "python-2.7.18.msi": ("https://www.python.org/ftp/python/2.7.18/python-2.7.18.msi",
                          "d901802e90026e9bad76b8a81f8dd7e43c7d7e8269d9281c9e9df7a9c40480a9",
                          "Python 2.7.18 (32-bit), for pyhiew"),
}
RUNTIME_INSTALL = [
    "rt\\vcredist_x86.exe /q /norestart",
    "echo %errorlevel% > out\\install-vcredist_x86.exe.txt",
    "msiexec /i C:\\probe\\rt\\python-2.7.18.msi /qn ALLUSERS=1 TARGETDIR=C:\\Python27",
    "echo %errorlevel% > out\\install-python-2.7.18.msi.txt",
]

# Module name: archive, member, file in the kit.
MODULES = {
    "XorBlock": ("XorBlock.zip", "XorBlock.hem", "mods/XorBlock.hem"),
    "PeEntryPointHere": ("PeEntryPointHere105.zip", "PeEntryPointHere.hem", "mods/PeEntryPointHere.hem"),
    "Sample1": ("HemSdk054.zip", "Compliled/Sample1.hem", "mods/Sample1.hem"),
    "Sample2": ("HemSdk054.zip", "Compliled/Sample2.hem", "mods/Sample2.hem"),
    "Sample3": ("HemSdk054.zip", "Compliled/Sample3.hem", "mods/Sample3.hem"),
    "Hashes": ("hem-hashes_v2.00.zip", "hem-hashes/Hashes_200.hem", "mods/Hashes_200.hem"),
    "CopyAs": ("hem-copyas-v2.00.zip", "hem-copyas/CopyAs.hem", "mods/CopyAs.hem"),
    "kiewtai": ("kiewtai-0.5.zip", "kiewtai.hem", "mods/kiewtai.hem"),
    "Elevate": ("Elevate103.zip", "Elevate.hem", "mods/Elevate.hem"),
    "HiewLua": ("HiewLua102.zip", "Hem/HiewLua.hem", "mods/HiewLua.hem"),
    "CalcLuator": ("CalcLuator102.zip", "Hem/CalcLuator.hem", "mods/CalcLuator.hem"),
    "SciView": ("SciView102.zip", "HEM/SciView.hem", "mods/SciView.hem"),
    "Entropy": ("EntropyAnalyzer102.zip", "Hem/Entropy.hem", "mods/Entropy.hem"),
    "PInvoker": ("PInvoker100.zip", "HEM/PInvoker.hem", "mods/PInvoker.hem"),
    "pyhiew": ("pyhiew030.zip", "pyhiew.hem", "mods/pyhiew.hem"),
    "PeVerify": ("PeVerify043.zip", "PeVerify.hem", "mods/PeVerify.hem"),
    "NamesPeMap": ("NamesPeMap130.zip", "NamesPeMap.hem", "mods/NamesPeMap.hem"),
    "WhereComesFrom": ("WhereComesFrom202.zip", "WhereComesFrom.hem", "mods/WhereComesFrom.hem"),
    "PESniffer": ("PESniffer102.zip", "Hem/PESniffer.hem", "mods/PESniffer.hem"),
    "LoadMapEx": ("LoadMapEx100.zip", "LoadMapEx.hem", "mods/LoadMapEx.hem"),
    "CheckSumAdjust": ("CheckSumAdjust133.zip", "CheckSumAdjust.hem", "mods/CheckSumAdjust.hem"),
}
# The kit folder holds hiewbie.exe and the helper, so it plays the HIEW
# folder: companion DLLs, settings and Lua scripts go there, as their
# installation notes say. Elevate reads its settings next to the module.
EXTRA_FILES = [
    ("Elevate103.zip", "Elevate.ini", "mods/Elevate.ini"),
    ("HiewLua102.zip", "HiewLua.dll", "HiewLua.dll"),
    ("CalcLuator102.zip", "LuaScripts/CalcLuatorInit.lua", "LuaScripts/CalcLuatorInit.lua"),
    ("EntropyAnalyzer102.zip", "EntropyViewer.dll", "EntropyViewer.dll"),
    ("EntropyAnalyzer102.zip", "EntropyViewer.cfg", "EntropyViewer.cfg"),
    ("PInvoker100.zip", "PInvokerViewer.dll", "PInvokerViewer.dll"),
    ("PInvoker100.zip", "PInvokerViewer.cfg", "PInvokerViewer.cfg"),
    ("PESniffer102.zip", "PESniffer.dll", "PESniffer.dll"),
    ("PESniffer102.zip", "Signs.txt", "Signs.txt"),
]
# pyhiew runs the scripts of the PyHiew folder next to the program.
PYHIEW_FOLDER = ("pyhiew030.zip", "PyHiew/")


def answers(*values: str) -> list[str]:
    out: list[str] = []
    for value in values:
        out += ["--hem-answer", value]
    return out


def peers(*names: str) -> list[str]:
    out: list[str] = []
    for name in names:
        out += ["--hem-peer", MODULES[name][2].replace("/", "\\")]
    return out


# Name, module, arguments before the file, input file, copy file or None.
SCENARIOS = [
    ("xor", "XorBlock", ["--mode", "hex", "--extension-block", "10:20", *answers("hex:FF")], "data.bin", "xor.bin"),
    ("xor-cancel", "XorBlock", ["--mode", "hex", "--extension-block", "10:20", *answers("Esc")], "data.bin", None),
    ("xor-no-block", "XorBlock", ["--mode", "hex", *answers("hex:FF")], "data.bin", None),
    ("pe-entry", "PeEntryPointHere", ["--mode", "code", "--offset", "500", *answers("y")], "pe.exe", "pe-entry.exe"),
    ("pe-entry-declined", "PeEntryPointHere", ["--mode", "code", "--offset", "500", *answers("n")], "pe.exe", None),
    ("pe-entry-read-only", "PeEntryPointHere",
     ["--read-only", "--mode", "code", "--offset", "500", *answers("y", "Enter")], "pe.exe", None),
    ("sample1", "Sample1", ["--mode", "hex", "--extension-block", "10:20", *answers(
        "1", "Enter", "2", "Enter", "3", "text:Probe", "4", "Enter", "6", "Break", "F2", "Enter", "5", "Enter")],
     "data.bin", None),
    # Item 4 calls Sample2 through Hem2Hem; Sample2 alone has nothing to run.
    ("sample1-sample2", "Sample1",
     ["--mode", "hex", "--extension-block", "10:20", *peers("Sample2"), *answers("4", "Enter")], "data.bin", None),
    ("sample2", "Sample2", ["--mode", "hex"], "data.bin", None),
    ("sample3-sum", "Sample3", ["--mode", "hex", "--extension-block", "400:410", *answers("3", "Enter")], "pe.exe", None),
    ("sample3-end", "Sample3", ["--mode", "hex", "--extension-block", "400:410", *answers("2")], "pe.exe", None),
    ("hashes", "Hashes", ["--mode", "hex", "--extension-block", "10:20", *answers("Esc")], "data.bin", None),
    ("copyas", "CopyAs", ["--mode", "hex", "--extension-block", "10:20", *answers("2")], "data.bin", None),
    # Item 69 of kiewtai's parser menu is MicrosoftPe.
    ("kiewtai-pe", "kiewtai", ["--mode", "hex", *answers("69", "Esc", "Esc", "Esc")], "pe.exe", None),
    ("elevate", "Elevate", ["--mode", "hex"], "data.bin", None),
    # HiewLua.hem finds HiewLua.dll in the kit folder; it only serves Hem2Hem.
    ("hiewlua", "HiewLua", ["--mode", "hex"], "data.bin", None),
    ("calcluator", "CalcLuator", ["--mode", "hex", *answers("Esc")], "data.bin", None),
    # CalcLuator shows its results in SciView and evaluates with HiewLua.
    ("calcluator-peers", "CalcLuator", ["--mode", "hex", *peers("SciView", "HiewLua"), *answers("Esc")],
     "data.bin", None),
    ("sciview", "SciView", ["--mode", "hex"], "data.bin", None),
    # Windows Server Core lacks these runtimes; the error names them.
    ("entropy", "Entropy", ["--mode", "hex"], "data.bin", None),
    ("pinvoker", "PInvoker", ["--mode", "hex"], "data.bin", None),
    ("pyhiew", "pyhiew", ["--mode", "hex"], "data.bin", None),
    # These predate data execution prevention: the first three are packed
    # with ASPack, and PE Sniffer's DLL runs code from its data section.
    ("peverify", "PeVerify", ["--mode", "code"], "pe.exe", None),
    ("names-pe-map", "NamesPeMap", ["--mode", "code", *answers("Esc")], "pe.exe", None),
    ("where-comes-from", "WhereComesFrom", ["--mode", "code"], "pe.exe", None),
    ("pe-sniffer", "PESniffer", ["--mode", "code", *answers("Enter")], "pe.exe", None),
    # There is no map file: LoadMapEx says so, then frees an invalid pointer.
    ("loadmapex", "LoadMapEx", ["--mode", "code", *answers("Esc", "Enter")], "pe.exe", None),
    # CheckSumAdjust rewrites TimeDateStamp in the file itself, through a
    # mapped view, so that the computed checksum matches the stored one.
    ("checksum-adjust", "CheckSumAdjust", ["--mode", "code", *answers("1")], "pe-checksum.exe", None),
]

# A record keeps this many lines of a longer window or menu, and their count.
SHOWN_LINES = 200

# The runtime scenarios. "window" runs the editor in a console window of its
# own, as on a desktop, and lists the windows the module opens; the other
# runs share the console of run.cmd, which has no window.
DECOMPRESSED = b"hiewbie decompress check\n" * 64
ZLIB_INPUT = zlib.compress(DECOMPRESSED, 9)
RUNTIME_SCENARIOS = [
    ("entropy-window", "Entropy", ["--mode", "hex", "--hem-timeout", "20"], "pe.exe", "window"),
    ("entropy-no-window", "Entropy", ["--mode", "hex", "--hem-timeout", "20"], "pe.exe", "console"),
    ("pinvoker-window", "PInvoker", ["--mode", "hex", "--hem-timeout", "20"], "pe.exe", "window"),
    # Python starts and PEiD reads its signatures within the time limit.
    ("pyhiew-hello", "pyhiew", ["--mode", "hex", "--hem-timeout", "30", *answers("4", "Enter")], "data.bin",
     "console"),
    ("pyhiew-peid", "pyhiew", ["--mode", "hex", "--hem-timeout", "30", *answers("6", "Enter")], "pe.exe",
     "console"),
    ("pyhiew-decompress", "pyhiew",
     ["--mode", "hex", "--hem-timeout", "30", "--extension-block", f"0:{len(ZLIB_INPUT):X}",
      *answers("2", "C:\\probe\\out\\decompressed.bin", "Enter")], "zlib.bin", "console"),
]

PROGRAMS = ("hiewbie.exe", "hiewbie-hem-host.exe")
INPUTS = ("data.bin", "pe.exe")
# Inputs that a scenario changes in place; the record lists the changed bytes.
CHANGING_INPUTS = ("pe-checksum.exe",)


def with_checksum(pe: bytes) -> bytes:
    """pe.exe with a nonzero CheckSum that a TimeDateStamp can reach: the
    file size plus 1234."""
    data = bytearray(pe)
    header = int.from_bytes(data[0x3C:0x40], "little")
    field = header + 24 + 64
    data[field:field + 4] = (len(data) + 0x1234).to_bytes(4, "little")
    return bytes(data)
RUNTIME_INPUTS = ("zlib.bin",)

# Starts the editor in a console window of its own and lists the windows of
# the helper while the module runs: their class, title and control texts.
# An ETW trace of the .NET runtime names the exceptions thrown in the helper,
# which the modules' viewers catch and report only as a generic error.
WINDOW_SCRIPT = r"""param($Name, [string[]]$Arguments)
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class HelperWindows {
    delegate bool Callback(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    static string Text(IntPtr window, bool name) {
        var text = new StringBuilder(1024);
        if (name) GetClassName(window, text, 1024); else GetWindowText(window, text, 1024);
        return text.ToString().Replace("\r", " ").Replace("\n", " ").Replace("\t", " ");
    }
    public static List<string> Of(int process) {
        var found = new List<string>();
        EnumWindows((window, data) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process) return true;
            var controls = new List<string>();
            EnumChildWindows(window, (child, unused) => {
                var text = Text(child, false);
                if (text.Length > 0) controls.Add(text);
                return true;
            }, IntPtr.Zero);
            found.Add(Text(window, true) + "\t" + Text(window, false) + "\t" + String.Join(" | ", controls));
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
'@
Set-Location C:\probe
logman create trace hemclr -p Microsoft-Windows-DotNETRuntime 0x8000 5 -o "C:\probe\out\$Name.etl" -ets | Out-Null
$editor = Start-Process -FilePath C:\probe\hiewbie.exe -ArgumentList $Arguments -WorkingDirectory C:\probe `
    -RedirectStandardOutput "out\$Name.json" -RedirectStandardError "out\$Name.err" -PassThru
$null = $editor.Handle
Start-Sleep -Seconds 10
$windows = @()
$helpers = @(Get-Process -Name hiewbie-hem-host -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
foreach ($helper in $helpers) {
    $windows += [HelperWindows]::Of($helper)
}
Set-Content -Path "out\$Name.windows.txt" -Value @($windows | Sort-Object)
$editor.WaitForExit()
Set-Content -Path "out\$Name.exit" -Value $editor.ExitCode
logman stop hemclr -ets | Out-Null
tracerpt "C:\probe\out\$Name.etl" -o "C:\probe\out\$Name.clr.xml" -of XML -y | Out-Null
$exceptions = @{}
$trace = Get-Content -Raw "out\$Name.clr.xml"
foreach ($entry in $trace -split '<Event xmlns=') {
    if ($entry -match 'ProcessID="(\d+)"' -and $helpers -contains [int]$Matches[1] -and
        $entry -match '<ExceptionType>(.*?)</ExceptionType><ExceptionMessage>(.*?)</ExceptionMessage>') {
        $key = [System.Net.WebUtility]::HtmlDecode("$($Matches[1])`t$($Matches[2])")
        $exceptions[$key] = 1 + [int]$exceptions[$key]
    }
}
Set-Content -Path "out\$Name.exceptions.txt" -Value @(
    $exceptions.Keys | Sort-Object | ForEach-Object { "$($exceptions[$_])`t$_" })
Remove-Item "out\$Name.etl", "out\$Name.clr.xml"
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def extract(archives: Path, archive: str, member: str) -> bytes:
    url, expected = ARCHIVES[archive]
    data = (archives / archive).read_bytes()
    if sha256(data) != expected:
        raise SystemExit(f"{archive} does not match the SHA-256 of {url}")
    with zipfile.ZipFile(archives / archive) as bundle:
        return bundle.read(member)


def extract_folder(archives: Path, archive: str, prefix: str, output: Path) -> None:
    url, expected = ARCHIVES[archive]
    if sha256((archives / archive).read_bytes()) != expected:
        raise SystemExit(f"{archive} does not match the SHA-256 of {url}")
    with zipfile.ZipFile(archives / archive) as bundle:
        for member in bundle.namelist():
            if member.startswith(prefix) and not member.endswith("/"):
                target = output / member
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(bundle.read(member))


def scenario_command(module: str, options: list[str], file: str, copy: str | None) -> list[str]:
    command = ["--run-hem", MODULES[module][2].replace("/", "\\"), "--json", *options]
    if copy:
        command += ["--extension-copy", f"out\\{copy}"]
    return command + [file]


def kit(arguments: argparse.Namespace) -> None:
    output: Path = arguments.output
    if output.exists():
        shutil.rmtree(output)
    (output / "mods").mkdir(parents=True)
    (output / "out").mkdir()
    for archive, member, path in [entry for entry in MODULES.values()] + EXTRA_FILES:
        (output / path).parent.mkdir(parents=True, exist_ok=True)
        (output / path).write_bytes(extract(arguments.archives, archive, member))
    runtimes: Path | None = arguments.runtimes
    if runtimes:
        (output / "rt").mkdir()
        for name, (url, expected, _) in RUNTIMES.items():
            data = (runtimes / name).read_bytes()
            if sha256(data) != expected:
                raise SystemExit(f"{name} does not match the SHA-256 of {url}")
            (output / "rt" / name).write_bytes(data)
        extract_folder(arguments.archives, *PYHIEW_FOLDER, output)
        (output / "zlib.bin").write_bytes(ZLIB_INPUT)
        (output / "window.ps1").write_text(WINDOW_SCRIPT.replace("\n", "\r\n"), encoding="utf-8-sig")
    release = arguments.target
    shutil.copyfile(release / "x86_64-pc-windows-msvc/release/hiewbie.exe", output / "hiewbie.exe")
    helper = release / "i686-pc-windows-msvc/release/hiewbie-hem-host.exe"
    shutil.copyfile(helper, output / "hiewbie-hem-host.exe")
    # A generated PE32 input: a copy of the helper built for this run.
    shutil.copyfile(helper, output / "pe.exe")
    (output / "pe-checksum.exe").write_bytes(with_checksum((output / "pe.exe").read_bytes()))
    (output / "data.bin").write_bytes(bytes(range(256)))

    lines = [
        "@echo off",
        "cd /d C:\\probe",
        # --extension-copy never replaces a file, so a reused container
        # starts with an empty output folder.
        "if exist out rmdir /s /q out",
        "mkdir out",
        "ver > out\\os.txt",
        'reg query "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion" /v UBR >> out\\os.txt',
        "echo %PROCESSOR_ARCHITECTURE% >> out\\os.txt",
    ]
    for name in INPUTS + CHANGING_INPUTS + PROGRAMS:
        lines.append(f"certutil -hashfile {name} SHA256 > out\\before-{name}.txt")
    for name, (_, _, path) in MODULES.items():
        lines.append(f"certutil -hashfile {path.replace('/', chr(92))} SHA256 > out\\module-{name}.txt")
    # A runtime kit runs only the scenarios that need the runtimes.
    for name, module, options, file, copy in [] if runtimes else SCENARIOS:
        command = ["hiewbie.exe", *scenario_command(module, options, file, copy)]
        lines.append(" ".join(command) + f" > out\\{name}.json 2> out\\{name}.err")
        lines.append(f"echo %errorlevel% > out\\{name}.exit")
        if copy:
            # docker cp cannot always copy these files out of a stopped
            # Hyper-V container; a hex dump in text survives.
            lines.append(f"certutil -f -encodehex out\\{copy} out\\{copy}.hex > nul")
    if runtimes:
        for name in RUNTIMES:
            lines.append(f"certutil -hashfile rt\\{name} SHA256 > out\\runtime-{name}.txt")
            lines.append(
                f'powershell -NoProfile -Command "(Get-AuthenticodeSignature rt\\{name}).Status" '
                f"> out\\signature-{name}.txt"
            )
        lines += RUNTIME_INSTALL
        for name in RUNTIME_INPUTS:
            lines.append(f"certutil -hashfile {name} SHA256 > out\\before-{name}.txt")
        for name, module, options, file, how in RUNTIME_SCENARIOS:
            command = scenario_command(module, options, file, None)
            if how == "window":
                quoted = ",".join(f"'{part}'" for part in command)
                lines.append(
                    "powershell -NoProfile -ExecutionPolicy Bypass -Command "
                    f"\"& C:\\probe\\window.ps1 -Name {name} -Arguments @({quoted})\""
                )
            else:
                lines.append(" ".join(["hiewbie.exe", *command]) + f" > out\\{name}.json 2> out\\{name}.err")
                lines.append(f"echo %errorlevel% > out\\{name}.exit")
        lines.append("certutil -hashfile out\\decompressed.bin SHA256 > out\\decompressed.txt")
        for name in RUNTIME_INPUTS:
            lines.append(f"certutil -hashfile {name} SHA256 > out\\after-{name}.txt")
    for name in INPUTS:
        lines.append(f"certutil -hashfile {name} SHA256 > out\\after-{name}.txt")
    for name in [] if runtimes else CHANGING_INPUTS:
        lines.append(f"certutil -f -encodehex {name} out\\after-{name}.hex > nul")
    lines.append("echo done > out\\done.txt")
    (output / "run.cmd").write_bytes(("\r\n".join(lines) + "\r\n").encode())
    print(output)


def reduce(arguments: argparse.Namespace) -> None:
    kit_dir: Path = arguments.kit
    outputs: Path = arguments.outputs

    def text(name: str) -> str:
        return (outputs / name).read_bytes().decode("utf-8", "replace").replace("\r\n", "\n")

    def certutil_hash(name: str) -> str | None:
        match = re.search(r"^([0-9a-f]{64})$", text(name).replace(" ", ""), re.M)
        return match.group(1) if match else None

    def decode_hex(name: str) -> bytes:
        data = bytearray()
        for line in text(name).splitlines():
            match = re.match(r"^[0-9a-f]+\t((?:[0-9a-f]{2}\s+){1,16})", line + " ")
            if match:
                data += bytes.fromhex(match.group(1))
        return bytes(data)

    runtime_kit = (kit_dir / "rt").is_dir()
    names = INPUTS + RUNTIME_INPUTS if runtime_kit else INPUTS
    inputs = {name: (kit_dir / name).read_bytes() for name in names}
    purpose = "Public HEM modules through the native 32-bit hiewbie helper on Windows x64 (WOW64)"
    if runtime_kit:
        purpose = ("Public HEM modules that need the Visual C++ 2010 runtime or Python 2.7, "
                   "through the native 32-bit hiewbie helper on Windows x64 (WOW64)")
    record = {
        "schema_version": 1,
        "purpose": purpose,
        "source_commit": arguments.commit,
        "reproduction": "scripts/hem_windows_reference.py",
        "host": {
            "os": [line for line in text("os.txt").splitlines() if line.strip()],
            "container": arguments.container,
            "programs": {
                name: {"sha256": certutil_hash(f"before-{name}.txt")} for name in PROGRAMS
            },
        },
        "inputs": {},
        "runtimes": {},
        "modules": {},
        "scenarios": [],
        "dynamic_win32_trace": None,
    }
    for name, data in inputs.items():
        local = sha256(data)
        before = certutil_hash(f"before-{name}.txt")
        after = certutil_hash(f"after-{name}.txt")
        record["inputs"][name] = {
            "description": {
                "data.bin": "bytes 00..FF",
                "pe.exe": "PE32 copy of the helper built for this run",
                "zlib.bin": "zlib stream of 64 copies of one test line",
            }[name],
            "size": len(data),
            "sha256": local,
            "unchanged": local == before == after,
        }
    for name in [] if runtime_kit else CHANGING_INPUTS:
        data = (kit_dir / name).read_bytes()
        changed = decode_hex(f"after-{name}.hex")
        record["inputs"][name] = {
            "description": "pe.exe with CheckSum set to its size plus 1234; checksum-adjust changes it",
            "size": len(data),
            "sha256": sha256(data),
            "copied_intact": sha256(data) == certutil_hash(f"before-{name}.txt"),
            "after_sha256": sha256(changed),
            "changed": [
                {"offset": f"{offset:X}", "before": f"{data[offset]:02X}", "after": f"{changed[offset]:02X}"}
                for offset in range(min(len(changed), len(data)))
                if changed[offset] != data[offset]
            ],
        }
    for name, (archive, member, _) in MODULES.items():
        record["modules"][name] = {
            "archive": ARCHIVES[archive][0],
            "archive_sha256": ARCHIVES[archive][1],
            "member": member,
            "sha256": certutil_hash(f"module-{name}.txt"),
        }
    if not runtime_kit:
        del record["runtimes"]
    for name, (url, expected, description) in RUNTIMES.items() if runtime_kit else []:
        record["runtimes"][name] = {
            "description": description,
            "url": url,
            "sha256": certutil_hash(f"runtime-{name}.txt"),
            "expected_sha256": expected,
            "signature": text(f"signature-{name}.txt").strip(),
            "install_exit_code": int(text(f"install-{name}.txt").strip()),
        }
    scenarios = [(name, module, options, file, None, how) for name, module, options, file, how in RUNTIME_SCENARIOS]
    if not runtime_kit:
        scenarios = [(name, module, options, file, copy, None) for name, module, options, file, copy in SCENARIOS]
    for name, module, options, file, copy, how in scenarios:
        stdout = text(f"{name}.json").strip()
        report = json.loads(stdout) if stdout else None
        for exchange in (report or {}).get("exchanges", []):
            lines = exchange.get("text")
            if isinstance(lines, list) and len(lines) > SHOWN_LINES:
                exchange["text"] = lines[:SHOWN_LINES]
                exchange["text_lines"] = len(lines)
        scenario = {
            "name": name,
            "module": module,
            "arguments": options,
            "input": file,
            "exit_code": int(text(f"{name}.exit").strip()),
            "stderr": text(f"{name}.err").strip(),
            "report": report,
        }
        if how:
            scenario["console"] = {
                "window": "a console window of the editor's own, as on a desktop",
                "console": "the console of run.cmd, which has no window",
            }[how]
        if how == "window":
            # Class, title and control texts of each window of the helper.
            scenario["helper_windows"] = [
                dict(zip(("class", "title", "controls"), line.split("\t", 2)))
                for line in text(f"{name}.windows.txt").splitlines()
                if line.strip()
            ]
            # .NET exceptions thrown in the helper while the module ran.
            scenario["helper_exceptions"] = [
                {"count": int(count), "type": kind, "message": message}
                for count, kind, message in (
                    line.split("\t", 2) for line in text(f"{name}.exceptions.txt").splitlines() if line.strip()
                )
            ]
        if copy:
            copied = decode_hex(f"{copy}.hex")
            original = inputs[file]
            scenario["copy"] = {
                "size": len(copied),
                "sha256": sha256(copied),
                "changed": [
                    {"offset": f"{offset:X}", "before": f"{original[offset]:02X}", "after": f"{copied[offset]:02X}"}
                    for offset in range(min(len(copied), len(original)))
                    if copied[offset] != original[offset]
                ],
            }
        record["scenarios"].append(scenario)
    if runtime_kit:
        written = certutil_hash("decompressed.txt")
        record["decompressed"] = {
            "file": "out\\decompressed.bin, written by pyhiew's Decompress script",
            "sha256": written,
            "matches_the_compressed_text": written == sha256(DECOMPRESSED),
        }
    arguments.record.write_text(json.dumps(record, indent=2) + "\n")
    print(arguments.record)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    making = commands.add_parser("kit")
    making.add_argument("--archives", type=Path, required=True)
    making.add_argument("--target", type=Path, required=True)
    making.add_argument("--output", type=Path, required=True)
    making.add_argument("--runtimes", type=Path)
    reducing = commands.add_parser("reduce")
    reducing.add_argument("--kit", type=Path, required=True)
    reducing.add_argument("--outputs", type=Path, required=True)
    reducing.add_argument("--commit", required=True)
    reducing.add_argument("--record", type=Path, required=True)
    reducing.add_argument("--container", default="")
    arguments = parser.parse_args()
    kit(arguments) if arguments.command == "kit" else reduce(arguments)


if __name__ == "__main__":
    main()
