#!/usr/bin/env python3
"""Reference run of public HEM modules through the 32-bit Windows helper.

The modules are third-party files that the repository does not redistribute.
`kit` checks the downloaded archives by SHA-256, extracts the modules and
writes a directory with the Windows editor, the helper, generated inputs and
`run.cmd`. Copy that directory to `C:\\probe` on Windows x64, run `run.cmd`,
and copy `C:\\probe\\out` back. `reduce` turns the outputs into one JSON record.

With `--runtimes DIR`, the kit also installs the runtimes some modules need,
from the official installers and packages in DIR, and runs the scenarios that
need them.
Use a fresh container for it: the installers change the system.

With `--dosprog DIR`, the kit also runs the dosprog modules. Their archives
are RAR 2.0, which Python cannot unpack: extract the modules with any unrar
into DIR, without their folders, and the kit checks each by its SHA-256.

    hem_windows_reference.py kit --archives DIR --target TARGET_DIR --output KIT [--runtimes DIR] [--dosprog DIR]
    hem_windows_reference.py reduce --kit KIT --outputs OUT --commit SHA --record FILE
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import re
import shutil
import struct
import urllib.request
import zlib
import zipfile
from pathlib import Path

ARCHIVES = {
    "XorBlock.zip": ("https://www.hiew.ru/files_hem/XorBlock.zip",
                     "de07497910d3cac2687b15864392369928095608c21bba1d09c53f271ae3bced"),
    "PeEntryPointHere105.zip": ("https://www.hiew.ru/files_hem/PeEntryPointHere105.zip",
                                "d823be6a639e3149def16354e371e91f8645d7e2d8e5a495c77fa9f416d097b9"),
    "HemSdk054.zip": ("https://www.hiew.ru/files/HemSdk054.zip",
                      "749900ef350477d444a5afb47e576570d7e5e2478cabc8a0798f60465cc113bc"),
    "hem-hashes_v2.00.zip": ("https://github.com/merces/hem-hashes/releases/download/v2.00/hem-hashes_v2.00.zip",
                             "4180bcb2231b04340b3a7ce643425444b31082916008f5d1da170e7cbf62d9ae"),
    "hem-copyas-v2.00.zip": ("https://github.com/merces/hem-copyas/releases/download/v2.00/hem-copyas-v2.00.zip",
                             "5e0f78246deb62a016c821845edd877d91d7a925fa6e28d1627a34778aec89ed"),
    "kiewtai-0.5.zip": ("https://github.com/taviso/kiewtai/releases/download/v0.5/kiewtai-0.5.zip",
                        "2a872490bbfbe3baa7c2614e1bf85d6a767b9e8fa90cd1d64411ee1e6bc122dd"),
    "Elevate103.zip": ("https://www.hiew.ru/files_hem/Elevate103.zip",
                       "a5938a827bef5993a99de0cfae51854449872a689730eee6d4980c15aa6b5554"),
    "HiewLua102.zip": ("https://www.hiew.ru/files_hem/HiewLua102.zip",
                       "ce902c9be41ea4e9e0e845292506461bfe3b53e2ddf6dc29e4585e615042e045"),
    "CalcLuator102.zip": ("https://www.hiew.ru/files_hem/CalcLuator102.zip",
                          "5090fe8217e712c2cfcb78fdd98f2bbbfb345808949a6d868c43e6cb1197008f"),
    "SciView102.zip": ("https://www.hiew.ru/files_hem/SciView102.zip",
                       "a89f5e347ed5e39126f5aa3d000bed53db125d5965c030ded7b3d2ec806c21b2"),
    "EntropyAnalyzer102.zip": ("https://www.hiew.ru/files_hem/EntropyAnalyzer102.zip",
                               "6ab6951c66cc2abd1f20ef965ed6ef9951c28660cbcfecf7d7a0f73254591cb0"),
    "PInvoker100.zip": ("https://www.hiew.ru/files_hem/PInvoker100.zip",
                        "8be8e96ed36aef127a4627a27b4f21a88e91e65aa1b81ef450c996b1c7200e00"),
    "pyhiew030.zip": ("https://www.hiew.ru/files_hem/pyhiew030.zip",
                      "39eac30142872470e3601498caf9f7ef78b6cccf00f36e4b594afbaf99ed7686"),
    "PeVerify043.zip": ("https://www.hiew.ru/files_hem/PeVerify043.zip",
                        "c5264cbf372fcc4048d87bd19b6178038130caa4a79f9b44107b29febb60fbb3"),
    "NamesPeMap130.zip": ("https://www.hiew.ru/files_hem/NamesPeMap130.zip",
                          "a8d38166b0839884066e6816128628d2326dbd527dffec60d923e3addb0da0a9"),
    "WhereComesFrom202.zip": ("https://www.hiew.ru/files_hem/WhereComesFrom202.zip",
                              "919f47b89a6df40c3aee71ba3cb25a7b99a3f9288449944747afb5b1862f7983"),
    "PESniffer102.zip": ("https://www.hiew.ru/files_hem/PESniffer102.zip",
                         "149551cdcd9c75e789c68cc16baaeb50603faa2bd8c687bce4d25bc33b8e189c"),
    "LoadMapEx100.zip": ("https://www.hiew.ru/files_hem/LoadMapEx100.zip",
                         "5e1a564282bedbfe42b47df838098a34ef249a4cca454dc1531e0203e5e53575"),
    "CheckSumAdjust133.zip": ("https://www.hiew.ru/files_hem/CheckSumAdjust133.zip",
                              "54afa4a7cd8446bf4bb79ac2643776f6aa397704e7e377d69bad8c51a9a074ac"),
    "AddBlock.zip": ("https://www.hiew.ru/files_hem/AddBlock.zip",
                     "e53381d777b6a835c5c302ee1dfebf44db47ae974cfea2cb1796e7e064ee7e8d"),
    "DSymLoad0105.zip": ("https://www.hiew.ru/files_hem/DSymLoad0105.zip",
                         "45f99e1521a9def14b0a7afb965f8ba2563a279479d17215a812d3fd77447cc3"),
    "ElTorito100.zip": ("https://www.hiew.ru/files_hem/ElTorito100.zip",
                        "241fcdd3373af61c11b2d88cf4f3cfd3c88c64011b6ae708ebfc708274b3f4ae"),
    "FileWalker112.zip": ("https://www.hiew.ru/files_hem/FileWalker112.zip",
                          "01d60abd35d925bc2bf73ef8ffe9f65acdc37007f3e266a6ec217d5665775e5c"),
    "HashCalc.zip": ("https://www.hiew.ru/files_hem/HashCalc.zip",
                     "ef9940d04b8601576502974e71433557209f2dd2a24ff5e817a1ab89d8cc9983"),
    "LibView101.zip": ("https://www.hiew.ru/files_hem/LibView101.zip",
                       "09e2b48ec0429671188ba0f675a5e71afda4d60d6ec47abbb00445fc92c3b536"),
    "MSVCUndec10.zip": ("https://www.hiew.ru/files_hem/MSVCUndec10.zip",
                        "abbd4aaa74bc2126d0f0ddcbf4e50ae308d631a1370fe5940d7a9c1d51b1489a"),
    "MapAndJump.zip": ("https://www.hiew.ru/files/MapAndJump.zip",
                       "48ef98f36b6f61c27961e1b96849e8317849b9faba5bd185d4c3fd8231de9d7f"),
    "mbytes2csrc.zip": ("https://www.hiew.ru/files_hem/mbytes2csrc.zip",
                        "081549f91643d72c87f66734e0671ab3a30741a9641b2ffeecccabef0f581f4c"),
    "TempLuator103.zip": ("https://www.hiew.ru/files/TempLuator103.zip",
                          "c05219045023b63bb0a63ae41c8da83322b9f4f709a6185379eff833f9db20f1"),
    "VerInfoX.zip": ("https://www.hiew.ru/files_hem/VerInfoX.zip",
                     "194130e9b71d37e12d6f4d6685bee40ed9a7e6d7334dd3a9183d343e5496aa85"),
    "pyhiew-v0.5.1.zip": ("https://github.com/0xeb/pyhiew/releases/download/v0.5.1/pyhiew-v0.5.1.zip",
                          "9e515cbb584ba1a68913725c9bec0ea49eb74a1bcc4ab7d07bb41f2fdee21757"),
    "hiewkey.zip": ("https://github.com/taviso/hiewkey/releases/download/v0.1/hiewkey.zip",
                    "0f161b5f665665dcaa8d54632db69503a12804caa50fb6bae7e553c4292a55d7"),
}

# Installers of runtimes that modules need: file, (URL, SHA-256, what it is).
RUNTIMES = {
    "vcredist_x86.exe": ("https://download.microsoft.com/download/C/6/D/C6D0FD4E-9E53-4897-9B91-836EBA2AACD3/vcredist_x86.exe",
                         "19c6d6e24901177d73528a28b0f13563ae5674b81f93cf466673ccc4c38ce828",
                         "Visual C++ 2010 SP1 runtime (x86), for EntropyAnalyzer and PInvoker"),
    "python-2.7.18.msi": ("https://www.python.org/ftp/python/2.7.18/python-2.7.18.msi",
                          "d901802e90026e9bad76b8a81f8dd7e43c7d7e8269d9281c9e9df7a9c40480a9",
                          "Python 2.7.18 (32-bit), for pyhiew 0.30"),
    # python.org lists only an MD5 for 2.5.4; the download matched it.
    "python-2.5.4.msi": ("https://www.python.org/ftp/python/2.5.4/python-2.5.4.msi",
                         "485e325c0189ae06ea4b0675d2502f8ee82ce301bd2e5aa1b5387cd3cdf650bd",
                         "Python 2.5.4 (32-bit), for the Python 2.5 module of pyhiew 0.30"),
    "python-3.15.3-embed-win32.zip": ("https://www.python.org/ftp/python/3.15.3/python-3.15.3-embed-win32.zip",
                                      "182d117abedca7bc2741039fef538c4048c144262ea421cff82bf3252b6db55c",
                                      "Python 3.15.3 embeddable package (32-bit), for pyhiew 0.5.1"),
}
# pyhiew 0.5.1 reads its scripts from the pyhiew folder next to the program
# that loaded it, the helper. Windows names ignore case, so that folder is
# pyhiew 0.30's PyHiew folder; pyhiew 0.5.1 runs from a copy of the programs in
# py3, with Python 3 and its own folder there.
PY3 = "py3"
# Modules that only a runtime kit carries: name, (archive, member, file in the kit).
RUNTIME_MODULES = {
    "pyhiew-python25": ("pyhiew030.zip", "python25/pyhiew.hem", "mods/pyhiew25.hem"),
    "pyhiew-0.5.1": ("pyhiew-v0.5.1.zip", "pyhiew.hem", "py3/pyhiew.hem"),
}
PY3_FOLDER = ("pyhiew-v0.5.1.zip", "pyhiew/")
# A package has no signature of its own; the file named here, after the
# install step, carries it.
RUNTIME_SIGNED = {"python-3.15.3-embed-win32.zip": "py3\\python315.dll"}
RUNTIME_INSTALL = [
    "rt\\vcredist_x86.exe /q /norestart",
    "echo %errorlevel% > out\\install-vcredist_x86.exe.txt",
    "msiexec /i C:\\probe\\rt\\python-2.7.18.msi /qn ALLUSERS=1 TARGETDIR=C:\\Python27",
    "echo %errorlevel% > out\\install-python-2.7.18.msi.txt",
    "msiexec /i C:\\probe\\rt\\python-2.5.4.msi /qn ALLUSERS=1 TARGETDIR=C:\\Python25",
    "echo %errorlevel% > out\\install-python-2.5.4.msi.txt",
    "tar -xf rt\\python-3.15.3-embed-win32.zip -C py3",
    "echo %errorlevel% > out\\install-python-3.15.3-embed-win32.zip.txt",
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
    "AddBlock": ("AddBlock.zip", "AddBlock.hem", "mods/AddBlock.hem"),
    "SubBlock": ("AddBlock.zip", "SubBlock.hem", "mods/SubBlock.hem"),
    "DSymLoad": ("DSymLoad0105.zip", "DSymLoad.hem", "mods/DSymLoad.hem"),
    "ElTorito": ("ElTorito100.zip", "ElTorito.hem", "mods/ElTorito.hem"),
    "FileWalker": ("FileWalker112.zip", "FileWalker.hem", "mods/FileWalker.hem"),
    "HashCalc": ("HashCalc.zip", "HashCalc.hem", "mods/HashCalc.hem"),
    "LibView": ("LibView101.zip", "LibView.hem", "mods/LibView.hem"),
    "MSVCUndec": ("MSVCUndec10.zip", "MSVCUndec.hem", "mods/MSVCUndec.hem"),
    "MapAndJump": ("MapAndJump.zip", "MapAndJump.hem", "mods/MapAndJump.hem"),
    "mbytes2csrc": ("mbytes2csrc.zip", "mbytes2csrc.hem", "mods/mbytes2csrc.hem"),
    "TempLuator": ("TempLuator103.zip", "Hem/TempLuator.hem", "mods/TempLuator.hem"),
    "VerInfoX": ("VerInfoX.zip", "verinfox.hem", "mods/verinfox.hem"),
    "KeyHelp": ("hiewkey.zip", "keyhelp.hem", "mods/keyhelp.hem"),
}
# dosprog modules: archive URL, archive SHA-256, member, member SHA-256, path.
DOSPROG = {
    "BASE64": ("https://old-dos.ru/dl.php?id=21237",
               "e2d72a4f7df71fc34309b2b8c7cf04fdf96bf8189218654463d94c1f078c2a7f", "BASE64.HEM",
               "74641e6423162be80c9342c9db9018f7bb5617a43e3febd916b8788f41dd1453", "mods/BASE64.hem"),
    "SECTOR": ("https://old-dos.ru/dl.php?id=21246",
               "7cec7f1b7b97bf0d13af4762817e4d888aa32a926a2fbe0ace7eb39ebade1bd1", "SECTOR.HEM",
               "77610799bd1e9b89e16f723c387f5ede1bd695731931108441cbc198acf917cc", "mods/SECTOR.hem"),
    "PE_TIME": ("https://old-dos.ru/dl.php?id=21269",
                "91005816b8adeb38321e7fcaf1f14bece7300e901c201bf75d87cbc738306a19", "PE_TIME.HEM",
                "a41908dcf7f30833bf352d650d535b37860297fdb9aa129065efd964289c848f", "mods/PE_TIME.hem"),
    "PE_SPLIT": ("https://old-dos.ru/dl.php?id=21271",
                 "bf284c8bb210bb0eba02dda12ce555604b91e90b6db2afef3c012bf42f1cb69d", "PE_SPLIT.HEM",
                 "d307294f445e5c64d3e2fbc063d4d6abea6ce33970bf9f4ae9ab4598e330a670", "mods/PE_SPLIT.hem"),
    "BL_FILE": ("https://old-dos.ru/dl.php?id=21283",
                "3e42cab83d6adf29b89a25856ea8e952518825ac1196cdede7b7acd916e752f4", "BL_FILE.HEM",
                "0740d3e14e683d1bec9dc04b6ee979de58dfe91dd91e918fff4cc43a6d99d8bb", "mods/BL_FILE.hem"),
    "MBYTES2": ("https://old-dos.ru/dl.php?id=22300",
                "5c167e45702c101da72d194b26de25a0276749f93fe81e83fd5c125b8b7f1da8", "MBYTES2.HEM",
                "d9c176f933e2840adf2b36be74a99b196be329e9927aa21ec8f05cf82a055ae1", "mods/MBYTES2.hem"),
    "PE_Win9x": ("https://old-dos.ru/dl.php?id=22653",
                 "bcd040d10e0182eba72ab7ccc99a0fd2675c0a2bf4ed08812372838e9cb374f2", "PE_WIN9X.HEM",
                 "8061f202f7090a66ca693420c94d472f84428b9d69767a86751e37bb8f42d5ba", "mods/PE_WIN9X.hem"),
    "PE_TAIL": ("https://old-dos.ru/dl.php?id=25428",
                "87e14274958b22296b8da638edc7271efab8654fbb5e082cc6f4b868ffff6971", "PE_TAIL!.HEM",
                "33c760b71d2538cbf39424a69b853c06a5c6968b6bc7b3d4198ff5a756f44012", "mods/PE_TAIL.hem"),
    "Locate": ("https://old-dos.ru/dl.php?id=25653",
               "bbee162f9cd65e93c660fafe9587dd1ec327861b03f613ba90547e1d8e13fcbe", "locate.HEM",
               "7f869455e168e8c06474e404b2c9370ae19f5ed02337a841da961e6c3859a789", "mods/locate.hem"),
    "cursor": ("https://old-dos.ru/dl.php?id=33688",
               "5b737c0cc74c6560667487ed1b4a1008ece3457a24561ed5d7857bcc85df18a4", "cursor.HEM",
               "0f8af2da9c27e123da16fbde5df9a219d6fc2257e94d116636d1d2749d28a01f", "mods/cursor.hem"),
    "CRACK": ("https://old-dos.ru/dl.php?id=44328",
              "952acc4123f345dc721dc1d8c423e50c0dba6d2bf288b9575fae298a5f992bb5", "crack.hem",
              "decafcb5b7254afabc44353772fe22e04532d8943045fc05b149725ab52bb67a", "mods/crack.hem"),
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
    ("DSymLoad0105.zip", "DSymLoad.ini", "mods/DSymLoad.ini"),
]
# TempLuator reads its templates from LuaScripts next to the program.
TEMPLUATOR_FOLDER = ("TempLuator103.zip", "LuaScripts/TempLuator/")
# pyhiew runs the scripts of the PyHiew folder next to the program.
PYHIEW_FOLDER = ("pyhiew030.zip", "PyHiew/")


def answers(*values: str) -> list[str]:
    out: list[str] = []
    for value in values:
        out += ["--hem-answer", value]
    return out


def module_path(name: str) -> str:
    if name in RUNTIME_MODULES:
        return RUNTIME_MODULES[name][2].replace("/", "\\")
    return (MODULES[name][2] if name in MODULES else DOSPROG[name][4]).replace("/", "\\")


def peers(*names: str) -> list[str]:
    out: list[str] = []
    for name in names:
        out += ["--hem-peer", module_path(name)]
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
    # Without a console window Elevate stops at its own breakpoint; with one,
    # see DIALOG_SCENARIOS.
    ("elevate", "Elevate", ["--mode", "hex"], "data.bin", None),
    # HiewLua.hem finds HiewLua.dll in the kit folder; it only serves Hem2Hem.
    ("hiewlua", "HiewLua", ["--mode", "hex"], "data.bin", None),
    ("calcluator", "CalcLuator", ["--mode", "hex", *answers("Esc")], "data.bin", None),
    # With its peers, CalcLuator works in a SciView window: see DIALOG_SCENARIOS.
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
    ("add-block", "AddBlock", ["--mode", "hex", "--extension-block", "10:20", *answers("hex:01")], "data.bin",
     "add-block.bin"),
    ("sub-block", "SubBlock", ["--mode", "hex", "--extension-block", "10:20", *answers("hex:01")], "data.bin",
     "sub-block.bin"),
    # Item 1 copies the block as C bytes to the clipboard of the container.
    ("mbytes2csrc", "mbytes2csrc", ["--mode", "hex", "--extension-block", "10:20", *answers("1")], "data.bin", None),
    ("keyhelp", "KeyHelp", ["--mode", "hex", *answers("Esc", "Enter")], "data.bin", None),
    # Item 2 is the local header of the second file in the generated ZIP.
    ("filewalker-zip", "FileWalker", ["--mode", "hex", *answers("2")], "files.zip", None),
    # Item 3 is the boot entry: its image starts at RBA 21.
    ("eltorito-iso", "ElTorito", ["--mode", "hex", *answers("3")], "boot.iso", None),
    ("libview-lib", "LibView", ["--mode", "hex", *answers("2")], "probe.lib", None),
    ("verinfox-dll", "VerInfoX", ["--mode", "code", *answers("Esc")], "ver.dll", None),
    # F12 loads the symbols of symbols.exe, a copy of the helper, from
    # hiewbie_hem_host.pdb next to it.
    ("dsymload-pdb", "DSymLoad", ["--mode", "code", "--hem-timeout", "60", *answers("F12")], "symbols.exe", None),
    # The map needs a file of 2 KiB or more and keys from the console, which
    # --run-hem does not give it.
    ("mapandjump-small", "MapAndJump", ["--mode", "hex"], "data.bin", None),
    # TempLuator shows its result in a SciView window: see DIALOG_SCENARIOS.
]

# Modules with dialogs of their own. click.ps1 runs the editor in a console
# window and works the helper's dialogs with window messages: find a window,
# press a button, pick tree and list items, type into a control and send it
# keys, read controls, close. Plans separate steps with ";" and fields with
# ":", so typed text has neither. The record keeps each step and the texts it
# read.
DIALOG_SCENARIOS = [
    # OK takes HashCalc's default algorithms; its window then shows the hashes
    # of the block, and closing it ends the module.
    ("hashcalc-dialog", "HashCalc", ["--mode", "hex", "--extension-block", "10:20", "--hem-timeout", "60"],
     "data.bin", "find:Select Hash Algorithms:0;press:1;window::RichEdit20A;wait:2;describe;close;wait:3"),
    # MSVC Demangler takes the decorated name at the cursor.
    ("msvcundec-dialog", "MSVCUndec", ["--mode", "hex", "--hem-timeout", "60"], "undec.bin",
     "find::1003;wait:2;read:1001;read:1002;read:1006;close;wait:3"),
    # End and Enter pick zip.lua, the last template; SciView shows the result
    # and no one closes its window.
    ("templuator-dialog", "TempLuator", ["--mode", "hex", "--hem-timeout", "30", *peers("SciView", "HiewLua")],
     "files.zip", "find:Select Template:0;tree:1000:0;wait:1;list:1001:35,13;window:SciView:;wait:5;describe"),
    # CalcLuator evaluates the line at the cursor of its SciView window with
    # F5 (key 116): a print of the editor's values, then a new cursor offset and
    # hiew.exit(), which ends the module.
    ("calcluator-dialog", "CalcLuator", ["--mode", "hex", "--hem-timeout", "60", *peers("SciView", "HiewLua")],
     "data.bin",
     "window:SciView:;wait:3;key:SciView:35,13;type:SciView:print(6*7, hiew.filesizelo, hiew.offsetlo);"
     "key:SciView:116;wait:2;describe;key:SciView:13;type:SciView:hiew.setoffset(64);key:SciView:116;"
     "key:SciView:13;type:SciView:hiew.exit();key:SciView:116;wait:4"),
    # Elevate starts the program GetModuleFileName(NULL) names again with the
    # runas verb, which the container's administrator account gets without a
    # question. The plan records the command lines of the programs it started
    # and stops them.
    ("elevate-console", "Elevate", ["--mode", "hex", "--hem-timeout", "30"], "data.bin",
     "wait:5;started:hiewbie.exe;started:hiewbie-hem-host.exe"),
]

# The dosprog scenarios run when the kit has the dosprog modules. `{tail}`
# stands for an offset in the tail of the first section of pe.exe.
DOSPROG_SCENARIOS = [
    ("base64", "BASE64", ["--mode", "hex", "--extension-block", "0:40", *answers("Esc")], "data.bin", None),
    ("bl-file", "BL_FILE", ["--mode", "hex", "--extension-block", "0:40", *answers("text:00000000")], "data.bin",
     None),
    ("crack", "CRACK", ["--mode", "hex", *answers(
        "text:C:\\probe\\orig.bin", "text:orig.bin.CRK", "text:Differences between orig.bin and data.bin", "Esc")],
     "data.bin", None),
    # cursor patches the host program's import of WriteConsoleOutputW.
    ("cursor", "cursor", ["--mode", "hex"], "data.bin", None),
    ("locate", "Locate", ["--mode", "hex", "--offset", "20", *answers("2", "text:hiewbie probe")], "data.bin",
     None),
    ("mbytes2", "MBYTES2", ["--mode", "hex", "--extension-block", "0:40", *answers("1", "1")], "data.bin", None),
    ("pe-split", "PE_SPLIT", ["--mode", "code", *answers("1", "Esc")], "pe.exe", None),
    ("pe-tail", "PE_TAIL", ["--mode", "code", "--offset", "{tail}", *answers("Esc")], "pe.exe", None),
    ("pe-time", "PE_TIME", ["--mode", "code", *answers("1", "Enter", "Esc")], "pe-time.exe", None),
    ("pe-win9x", "PE_Win9x", ["--mode", "code", *answers("Enter", "Esc")], "pe.exe", "pe-win9x.exe"),
    ("sector-logical", "SECTOR",
     ["--mode", "hex", *answers("2", "text: Drive: C   Sector: 000000 NumOfSectors: 001 ")], "data.bin", None),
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
    # The same scripts through pyhiew 0.30's module for Python 2.5.
    ("pyhiew25-hello", "pyhiew-python25", ["--mode", "hex", "--hem-timeout", "30", *answers("4", "Enter")],
     "data.bin", "console"),
    ("pyhiew25-decompress", "pyhiew-python25",
     ["--mode", "hex", "--hem-timeout", "30", "--extension-block", f"0:{len(ZLIB_INPUT):X}",
      *answers("2", "C:\\probe\\out\\decompressed25.bin", "Enter")], "zlib.bin", "console"),
]
# pyhiew 0.5.1 scenarios, run by py3\hiewbie.exe: name, arguments before the
# file, input file, copy file or None. The numbers pick scripts in its script
# browser, which lists the pyhiew folder by name.
PY3_SCENARIOS = [
    ("pyhiew3-browser", ["--mode", "hex", "--hem-timeout", "30", *answers("Esc")], "data.bin", None),
    ("pyhiew3-hello", ["--mode", "hex", "--hem-timeout", "30", *answers("10", "Enter")], "data.bin", None),
    ("pyhiew3-read", ["--mode", "hex", "--hem-timeout", "30", *answers("14", "Enter")], "data.bin", None),
    ("pyhiew3-getstring", ["--mode", "hex", "--hem-timeout", "30", *answers("8", "text:hiewbie", "Enter")],
     "data.bin", None),
    ("pyhiew3-version", ["--mode", "hex", "--hem-timeout", "30", *answers("16", "Enter")], "data.bin", None),
    ("pyhiew3-getdata", ["--mode", "hex", "--offset", "20", "--hem-timeout", "30", *answers("7", "Enter")],
     "data.bin", None),
    ("pyhiew3-names", ["--mode", "hex", "--offset", "20", "--hem-timeout", "30", *answers("12", "Enter")],
     "data.bin", None),
    ("pyhiew3-block", ["--mode", "hex", "--hem-timeout", "30", *answers("5", "Enter")], "data.bin", None),
    # pe.exe has a run of CC bytes, so the forward, next and backward searches
    # all find a match.
    ("pyhiew3-find", ["--mode", "hex", "--hem-timeout", "30", *answers("6", "Enter", "Enter", "Enter")],
     "pe.exe", None),
    ("pyhiew3-menu", ["--mode", "hex", "--hem-timeout", "30", *answers("11", "3", "Enter", "Esc", "Enter")],
     "data.bin", None),
    ("pyhiew3-window", ["--mode", "hex", "--hem-timeout", "30", *answers("18", "Enter", "F1", "Enter", "F10")],
     "data.bin", None),
    # F1 is Yes in its confirmation window.
    ("pyhiew3-write", ["--mode", "hex", "--hem-timeout", "30", *answers("19", "F1", "Enter")],
     "data.bin", "pyhiew3-write.bin"),
    ("pyhiew3-decompress",
     ["--mode", "hex", "--hem-timeout", "30", "--extension-block", f"0:{len(ZLIB_INPUT):X}",
      *answers("2", "C:\\probe\\out\\decompressed3.bin", "Enter")], "zlib.bin", None),
    # The 0.5.1 archive has no signature file, and the container has no PyQt5.
    ("pyhiew3-peid", ["--mode", "hex", "--hem-timeout", "30", *answers("22", "Enter", "Enter")], "pe.exe", None),
    ("pyhiew3-entropy", ["--mode", "hex", "--hem-timeout", "30", *answers("3", "Enter")], "pe.exe", None),
]
# Files that the pyhiew Decompress scripts write: file, writer.
DECOMPRESSED_FILES = {
    "decompressed.bin": "pyhiew 0.30 on Python 2.7",
    "decompressed25.bin": "pyhiew 0.30 on Python 2.5",
    "decompressed3.bin": "pyhiew 0.5.1",
}

PROGRAMS = ("hiewbie.exe", "hiewbie-hem-host.exe", "hiewbie_hem_host.pdb")
INPUTS = ("data.bin", "pe.exe", "symbols.exe", "files.zip", "boot.iso", "probe.lib", "orig.bin", "undec.bin")
# Files of the container that scenarios read: name, source.
SYSTEM_INPUTS = {"ver.dll": "%SystemRoot%\\SysWOW64\\version.dll"}
# Inputs that a scenario changes in place; the record lists the changed bytes.
CHANGING_INPUTS = {
    "pe-checksum.exe": "pe.exe with CheckSum set to its size plus 1234; checksum-adjust changes it",
    "pe-time.exe": "a copy of pe.exe; pe-time sets its file time from TimeDateStamp and leaves the bytes",
}
# Files the modules write into the kit folder; the record keeps their text.
TEXT_OUTPUTS = ("orig.bin.CRK", "Locate.txt", "pe.exe.PE")
# A record keeps this many of the names a module proposes, and their count.
SHOWN_LABELS = 200


# The generated PE32 input. Its layout keeps the offsets that scenarios name:
# .text starts at file offset 400 (Sample3's block), a function starts at 500
# (PeEntryPointHere), and .text has a tail past its virtual size (PE_TAIL).
PE_BASE = 0x400000
PE_TIME = 0x5F5E1000  # TimeDateStamp: 2020-09-13 12:26:40 UTC.
PE_SECTIONS = (
    # Name, RVA, file offset, raw size, characteristics.
    (b".text", 0x1000, 0x400, 0x400, 0x60000020),
    (b".rdata", 0x2000, 0x800, 0x200, 0x40000040),
    (b".data", 0x3000, 0xA00, 0x200, 0xC0000040),
    (b".reloc", 0x4000, 0xC00, 0x200, 0x42000040),
)
PE_TEXT_SIZE = 0x300
PE_IMPORTS = (b"ExitProcess", b"GetModuleHandleA")


def pe_input() -> bytes:
    """A small PE32 console program with code that calls, jumps and loads
    absolute addresses, imports from KERNEL32.dll, base relocations, runs of
    CC between functions and a tail past the virtual size of .text. It is
    generated here, so a rebuild of the helper does not change it."""
    image = {name: bytearray(size) for name, _, _, size, _ in PE_SECTIONS}
    rva = {name: address for name, address, _, _, _ in PE_SECTIONS}
    relocations: list[int] = []

    def absolute(section: bytes, offset: int, target: int) -> bytes:
        relocations.append(rva[section] + offset)
        return (PE_BASE + target).to_bytes(4, "little")

    # .rdata: the import address table, one descriptor, the lookup table, the
    # hint/name entries and the library name.
    rdata = image[b".rdata"]
    iat, descriptor, lookup, names = 0x00, 0x10, 0x40, 0x60
    hints = []
    position = names
    for name in PE_IMPORTS:
        hints.append(rva[b".rdata"] + position)
        entry = b"\0\0" + name + b"\0"
        entry += b"\0" * (len(entry) % 2)
        rdata[position:position + len(entry)] = entry
        position += len(entry)
    library = position
    rdata[library:library + 13] = b"KERNEL32.dll\0"
    for index, hint in enumerate(hints):
        struct.pack_into("<I", rdata, iat + 4 * index, hint)
        struct.pack_into("<I", rdata, lookup + 4 * index, hint)
    struct.pack_into("<IIIII", rdata, descriptor, rva[b".rdata"] + lookup, 0, 0,
                     rva[b".rdata"] + library, rva[b".rdata"] + iat)
    exit_process, get_module = rva[b".rdata"] + iat, rva[b".rdata"] + iat + 4

    # .data: the module handle, a loop count, two pointers to code and a text.
    data = image[b".data"]
    handle, count, pointers = 0x00, 0x04, 0x08
    struct.pack_into("<I", data, count, 5)
    text = image[b".text"]
    text[:PE_TEXT_SIZE] = b"\xCC" * PE_TEXT_SIZE
    start, loop, helper = 0x000, 0x040, 0x100
    data[pointers:pointers + 4] = absolute(b".data", pointers, rva[b".text"] + helper)
    data[pointers + 4:pointers + 8] = absolute(b".data", pointers + 4, rva[b".text"] + loop)
    data[0x10:0x30] = b"hiewbie generated PE32 input\0\0\0\0"

    def call(at: int, target: int) -> bytes:
        return b"\xE8" + (target - (at + 5)).to_bytes(4, "little", signed=True)

    # The entry point: get the module handle, store it, call both functions
    # and exit.
    code = bytearray(b"\x55\x8B\xEC\x6A\x00\xFF\x15")
    code += absolute(b".text", start + len(code), get_module)
    code += b"\xA3" + absolute(b".text", start + len(code) + 1, rva[b".data"] + handle)
    code += call(start + len(code), helper)
    code += call(start + len(code), loop)
    code += b"\x6A\x00\xFF\x15" + absolute(b".text", start + len(code) + 4, exit_process)
    code += b"\x5D\xC3"
    text[start:start + len(code)] = code
    # A loop that counts down the value in .data.
    code = bytearray(b"\x8B\x0D")
    code += absolute(b".text", loop + len(code), rva[b".data"] + count)
    code += b"\x85\xC9\x74\x03\x49\x75\xFD\xC3"
    text[loop:loop + len(code)] = code
    # A function at file offset 500 that calls the loop through its pointer.
    code = bytearray(b"\x55\x8B\xEC\xB8\x01\x00\x00\x00\xFF\x15")
    code += absolute(b".text", helper + len(code), rva[b".data"] + pointers + 4)
    code += call(helper + len(code), loop)
    code += b"\x5D\xC3"
    text[helper:helper + len(code)] = code

    # .reloc: one block per page, padded to four bytes.
    reloc = bytearray()
    for page in sorted({address & ~0xFFF for address in relocations}):
        entries = [0x3000 | (address & 0xFFF) for address in sorted(relocations) if address & ~0xFFF == page]
        if len(entries) % 2:
            entries.append(0)
        reloc += struct.pack("<II", page, 8 + 2 * len(entries)) + struct.pack(f"<{len(entries)}H", *entries)
    image[b".reloc"][:len(reloc)] = reloc

    virtual_sizes = {b".text": PE_TEXT_SIZE, b".rdata": library + 13, b".data": 0x30, b".reloc": len(reloc)}
    stub = bytearray(0x80)
    stub[:2] = b"MZ"
    struct.pack_into("<HHHHHHHHH", stub, 2, 0x90, 3, 0, 4, 0, 0xFFFF, 0, 0xB8, 0)
    struct.pack_into("<H", stub, 0x18, 0x40)
    struct.pack_into("<I", stub, 0x3C, 0x80)
    # The DOS stub prints its message and exits.
    message = b"hiewbie test input: not a DOS program.\r\n$"
    stub[0x40:0x4E] = b"\x0E\x1F\xBA\x0E\x00\xB4\x09\xCD\x21\xB8\x01\x4C\xCD\x21"
    stub[0x4E:0x4E + len(message)] = message

    header = bytearray(b"PE\0\0")
    header += struct.pack("<HHIIIHH", 0x14C, len(PE_SECTIONS), PE_TIME, 0, 0, 0xE0, 0x0102)
    data_directories = [(0, 0)] * 16
    data_directories[1] = (rva[b".rdata"] + descriptor, 40)
    data_directories[5] = (rva[b".reloc"], len(reloc))
    data_directories[12] = (rva[b".rdata"] + iat, 4 * (len(PE_IMPORTS) + 1))
    header += struct.pack(
        "<HBBIIIIIIIIIHHHHHHIIIIHHIIIIII",
        0x10B, 14, 0, 0x400, 0x400, 0, rva[b".text"] + start, rva[b".text"], rva[b".rdata"],
        PE_BASE, 0x1000, 0x200, 6, 0, 0, 0, 6, 0, 0, 0x5000, 0x400, 0, 3, 0x8140,
        0x100000, 0x1000, 0x100000, 0x1000, 0, 16,
    )
    for address, size in data_directories:
        header += struct.pack("<II", address, size)
    for name, address, offset, size, flags in PE_SECTIONS:
        header += struct.pack("<8sIIIIIIHHI", name, virtual_sizes[name], address, size, offset, 0, 0, 0, 0,
                              flags)
    headers = bytes(stub + header)
    headers += bytes(0x400 - len(headers))
    return headers + b"".join(bytes(image[name]) for name, _, _, _, _ in PE_SECTIONS)


def with_checksum(pe: bytes) -> bytes:
    """pe.exe with a nonzero CheckSum that a TimeDateStamp can reach: the
    file size plus 1234."""
    data = bytearray(pe)
    header = int.from_bytes(data[0x3C:0x40], "little")
    field = header + 24 + 64
    data[field:field + 4] = (len(data) + 0x1234).to_bytes(4, "little")
    return bytes(data)


def pe_tail(pe: bytes) -> str:
    """A file offset in the tail of the first section whose raw size exceeds
    its virtual size, in hexadecimal."""
    header = int.from_bytes(pe[0x3C:0x40], "little")
    count = int.from_bytes(pe[header + 6:header + 8], "little")
    table = header + 24 + int.from_bytes(pe[header + 20:header + 22], "little")
    for index in range(count):
        virtual, _, raw_size, raw = struct.unpack_from("<IIII", pe, table + 40 * index + 8)
        if virtual + 4 < raw_size:
            return f"{raw + virtual + 4:X}"
    raise SystemExit("pe.exe has no section tail")


def with_tail(options: list[str], pe: bytes) -> list[str]:
    return [pe_tail(pe) if option == "{tail}" else option for option in options]


# A decorated C++ name for MSVC Demangler, at offset 0.
DECORATED = b"?probe@@YAHH@Z"
DEMANGLED = "int __cdecl probe(int)"


def crc32_mpeg2(data: bytes) -> int:
    """CRC-32/MPEG-2, the CRC that HashCalc names after MPEG-2."""
    crc = 0xFFFFFFFF
    for byte in data:
        crc ^= byte << 24
        for _ in range(8):
            crc = ((crc << 1) ^ 0x04C11DB7 if crc & 0x80000000 else crc << 1) & 0xFFFFFFFF
    return crc


def dialog_checks(name: str, steps: str, inputs: dict[str, bytes], report: dict | None) -> dict[str, bool]:
    """What the dialogs showed, compared with values computed here."""
    if name == "elevate-console":
        return {
            "started the editor at the mode and offset":
                'started hiewbie.exe: "C:\\probe\\hiewbie.exe" /Oh=00000000 "C:\\probe\\data.bin"' in steps,
            "started no helper": "started hiewbie-hem-host.exe: none" in steps,
            "returned what ShellExecuteEx returned": (report or {}).get("result") == 1,
        }
    if name == "calcluator-dialog":
        # Lua's print separates values with tabs, which the steps show as spaces.
        return {
            "printed 6*7, the file size and the cursor offset":
                re.search(rf"\\r\\n42 {len(inputs['data.bin'])} 0(?!\d)", steps) is not None,
            "returned the offset hiew.setoffset gave": (report or {}).get("set_offset") == "40",
        }
    if name == "hashcalc-dialog":
        block = inputs["data.bin"][0x10:0x20]
        expected = {algorithm: hashlib.new(algorithm.lower(), block).hexdigest()
                    for algorithm in ("MD5", "SHA1", "SHA256", "SHA384", "SHA512")}
        shown = dict(re.findall(r"\b(MD5|SHA1|SHA256|SHA384|SHA512): ([0-9a-f]+)", steps))
        checks = {algorithm: shown[algorithm] == digest for algorithm, digest in expected.items() if algorithm in shown}
        crc = re.search(r"CRC32: ((?:[0-9a-f]{2} ){3}[0-9a-f]{2})", steps)
        if crc:
            checks["CRC-32/MPEG-2"] = int(crc.group(1).replace(" ", ""), 16) == crc32_mpeg2(block)
        return checks
    if name == "msvcundec-dialog":
        return {"demangled": f"read 1002 '{DEMANGLED}'" in steps}
    if name == "templuator-dialog":
        with zipfile.ZipFile(io.BytesIO(inputs["files.zip"])) as archive:
            member = archive.infolist()[0]
        return {
            "first member CRC-32": f"CRC32             = 0x{member.CRC:08x};" in steps,
            "first member name": f'"{member.filename}"' in steps,
        }
    return {}


def original_for_crack() -> bytes:
    """data.bin before three bytes changed, for CRACK to compare with."""
    data = bytearray(range(256))
    for offset in (0x10, 0x20, 0x30):
        data[offset] ^= 0x5A
    return bytes(data)


def zip_input() -> bytes:
    """A ZIP with one stored and one deflated file and fixed dates."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        archive.writestr(zipfile.ZipInfo("hiewbie.txt", (2026, 1, 1, 0, 0, 0)), b"hiewbie FileWalker check\n")
        info = zipfile.ZipInfo("lines.txt", (2026, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        archive.writestr(info, b"one line of text\n" * 32)
    return buffer.getvalue()


def both_endian(value: int, size: int) -> bytes:
    return value.to_bytes(size, "little") + value.to_bytes(size, "big")


def directory_record(extent: int, size: int, name: bytes) -> bytes:
    body = (bytes(1) + both_endian(extent, 4) + both_endian(size, 4) + bytes(7) + bytes([2, 0, 0])
            + both_endian(1, 2) + bytes([len(name)]) + name)
    length = 1 + len(body)
    return bytes([length + length % 2]) + body + bytes(length % 2)


def iso_input() -> bytes:
    """A 22-sector ISO 9660 image with an El Torito boot catalog in sector 20
    and a four-sector no-emulation boot image at RBA 21."""
    sector, sectors = 2048, 22
    image = bytearray(sector * sectors)
    primary = bytearray(sector)
    primary[0:7] = b"\x01CD001\x01"
    primary[8:40] = b"HIEWBIE".ljust(32)
    primary[40:72] = b"HIEWBIE_ELTORITO".ljust(32)
    primary[80:88] = both_endian(sectors, 4)
    primary[120:124] = both_endian(1, 2)
    primary[124:128] = both_endian(1, 2)
    primary[128:132] = both_endian(sector, 2)
    root = directory_record(19, sector, b"\0")
    primary[156:156 + len(root)] = root
    primary[881] = 1
    image[16 * sector:17 * sector] = primary
    boot = bytearray(sector)
    boot[0:7] = b"\x00CD001\x01"
    boot[7:39] = b"EL TORITO SPECIFICATION".ljust(32, b"\0")
    boot[0x47:0x4B] = (20).to_bytes(4, "little")
    image[17 * sector:18 * sector] = boot
    image[18 * sector:18 * sector + 7] = b"\xffCD001\x01"
    entries = directory_record(19, sector, b"\0") + directory_record(19, sector, b"\x01")
    image[19 * sector:19 * sector + len(entries)] = entries
    validation = bytearray(32)
    validation[0] = 1
    validation[4:28] = b"hiewbie".ljust(24, b"\0")
    validation[30:32] = b"\x55\xaa"
    total = sum(struct.unpack("<16H", bytes(validation)))
    validation[28:30] = ((-total) & 0xFFFF).to_bytes(2, "little")
    default = struct.pack("<BBHBBHI", 0x88, 0, 0, 0, 0, 4, 21) + bytes(20)
    image[20 * sector:20 * sector + 64] = bytes(validation) + default
    image[21 * sector:21 * sector + 18] = b"hiewbie boot image"
    image[21 * sector + 510:21 * sector + 512] = b"\x55\xaa"
    return bytes(image)


def coff_object() -> bytes:
    """An i386 COFF object: one 4-byte .text section and two external
    function symbols, one with a name in the string table."""
    code = b"\x31\xc0\xc3\x90"
    raw = 20 + 40
    long_name = b"_hiewbie_library_probe\0"
    header = struct.pack("<HHIIIHH", 0x14C, 1, 0, raw + len(code), 2, 0, 0)
    section = b".text\0\0\0" + struct.pack("<IIIIIIHHI", 0, 0, len(code), raw, 0, 0, 0, 0, 0x60500020)
    short = b"_probe\0\0" + struct.pack("<IhHBB", 0, 1, 0x20, 2, 0)
    named = struct.pack("<II", 0, 4) + struct.pack("<IhHBB", 0, 1, 0x20, 2, 0)
    return header + section + code + short + named + struct.pack("<I", 4 + len(long_name)) + long_name


def ar_member(name: bytes, data: bytes) -> bytes:
    header = name.ljust(16) + b"0".ljust(12) + bytes(b" " * 12) + b"0".ljust(8)
    header += str(len(data)).encode().ljust(10) + b"`\n"
    return header + data + b"\n" * (len(data) % 2)


def lib_input() -> bytes:
    """A COFF library with both linker members and one object."""
    names = [b"_hiewbie_library_probe", b"_probe"]
    strings = b"".join(name + b"\0" for name in names)
    first_size = 4 + 4 * len(names) + len(strings)
    second_size = 12 + 2 * len(names) + len(strings)
    offset = 8 + 60 + first_size + first_size % 2 + 60 + second_size + second_size % 2
    first = struct.pack(">I", len(names)) + struct.pack(">I", offset) * len(names) + strings
    second = struct.pack("<III", 1, offset, len(names)) + struct.pack("<H", 1) * len(names) + strings
    library = b"!<arch>\n" + ar_member(b"/", first) + ar_member(b"/", second)
    assert len(library) == offset
    return library + ar_member(b"probe.obj/", coff_object())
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

# Runs the editor in a console window and works the helper's dialogs with window
# messages, following a plan of steps separated by semicolons.
CLICK_SCRIPT = r"""param($Name, [string[]]$Arguments, [string]$Plan)
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Ui {
    delegate bool Callback(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string className, string title);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, int message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr SendText(IntPtr window, int message, IntPtr wparam, StringBuilder lparam);
    public static string Text(IntPtr window) {
        var text = new StringBuilder(65536);
        SendText(window, 0x000D, (IntPtr)65536, text);
        return text.ToString().Replace("\r", "\\r").Replace("\n", "\\n").Replace("\t", " ");
    }
    public static string Class(IntPtr window) { var t = new StringBuilder(256); GetClassName(window, t, 256); return t.ToString(); }
    public static List<IntPtr> Tops(int process) {
        var found = new List<IntPtr>();
        EnumWindows((window, data) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner == process) found.Add(window);
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static List<string> Describe(int process) {
        var lines = new List<string>();
        foreach (var top in Tops(process)) {
            lines.Add("window " + Class(top) + " '" + Text(top) + "'");
            EnumChildWindows(top, (child, unused) => {
                var text = Text(child);
                if (text.Length > 0) lines.Add("   " + Class(child) + " '" + (text.Length > 4000 ? text.Substring(0, 4000) : text) + "'");
                return true;
            }, IntPtr.Zero);
        }
        return lines;
    }
}
'@
Set-Location C:\probe
$log = @()
$editor = Start-Process -FilePath C:\probe\hiewbie.exe -ArgumentList $Arguments -WorkingDirectory C:\probe `
    -RedirectStandardOutput "out\$Name.json" -RedirectStandardError "out\$Name.err" -PassThru
$null = $editor.Handle
function Helper { @(Get-Process -Name hiewbie-hem-host -ErrorAction SilentlyContinue | ForEach-Object { $_.Id }) | Select-Object -First 1 }
function Window([string]$prefix, [string]$childClass) {
    for ($i = 0; $i -lt 60; $i++) {
        $helper = Helper
        if ($helper) {
            foreach ($top in [Ui]::Tops($helper)) {
                if ($prefix -and -not [Ui]::Text($top).StartsWith($prefix)) { continue }
                if ($childClass -and [Ui]::FindWindowEx($top, [IntPtr]::Zero, $childClass, $null) -eq [IntPtr]::Zero) { continue }
                return $top
            }
        }
        Start-Sleep -Milliseconds 500
    }
    return [IntPtr]::Zero
}
function Dialog([string]$title, [int]$child) {
    for ($i = 0; $i -lt 60; $i++) {
        $helper = Helper
        if ($helper) {
            foreach ($top in [Ui]::Tops($helper)) {
                if ([Ui]::Class($top) -ne '#32770') { continue }
                if ($title -and [Ui]::Text($top) -ne $title) { continue }
                if ($child -and [Ui]::GetDlgItem($top, $child) -eq [IntPtr]::Zero) { continue }
                return $top
            }
        }
        Start-Sleep -Milliseconds 500
    }
    return [IntPtr]::Zero
}
foreach ($step in $Plan -split ';') {
    $parts = $step -split ':'
    switch ($parts[0]) {
        'find' { $dialog = Dialog $parts[1] ([int]$parts[2]); $log += "find '$($parts[1])' $($parts[2]) -> $dialog" }
        'window' { $dialog = Window $parts[1] $parts[2]; $log += "window '$($parts[1])' '$($parts[2])' -> $dialog" }
        'check' { $button = [Ui]::GetDlgItem($dialog, [int]$parts[1]); [Ui]::SendMessage($button, 0x00F5, 0, 0) | Out-Null
                  $state = [Ui]::SendMessage($button, 0x00F0, 0, 0); $log += "click $($parts[1]) '$([Ui]::Text($button))' state=$state" }
        'press' { $button = [Ui]::GetDlgItem($dialog, [int]$parts[1]); $log += "press $($parts[1]) '$([Ui]::Text($button))'"
                  [Ui]::PostMessage($button, 0x00F5, 0, 0) | Out-Null }
        'read' { $log += "read $($parts[1]) '$([Ui]::Text([Ui]::GetDlgItem($dialog, [int]$parts[1])))'" }
        'close' { $log += "close"; [Ui]::PostMessage($dialog, 0x0010, 0, 0) | Out-Null }
        'command' { $log += "command $($parts[1])"; [Ui]::PostMessage($dialog, 0x0111, [IntPtr][int]$parts[1], 0) | Out-Null }
        'tree' {
            $tree = [Ui]::GetDlgItem($dialog, [int]$parts[1])
            $item = [Ui]::SendMessage($tree, 0x110A, 0, 0)
            for ($n = 0; $n -lt [int]$parts[2]; $n++) { $item = [Ui]::SendMessage($tree, 0x110A, 1, $item) }
            $selected = [Ui]::SendMessage($tree, 0x110B, 9, $item)
            $log += "tree item $($parts[2]) $item selected=$selected"
        }
        'list' {
            $list = [Ui]::GetDlgItem($dialog, [int]$parts[1])
            $log += "list items=$([Ui]::SendMessage($list, 0x1004, 0, 0))"
            foreach ($key in ($parts[2] -split ',')) { [Ui]::PostMessage($list, 0x0100, [IntPtr][int]$key, 0) | Out-Null; Start-Sleep -Milliseconds 300 }
            $log += "list keys $($parts[2]) selected=$([Ui]::SendMessage($list, 0x100C, -1, 2))"
        }
        'type' {
            $target = [Ui]::FindWindowEx($dialog, [IntPtr]::Zero, $parts[1], $null)
            $log += "type $($parts[1]) '$($parts[2])'"
            foreach ($char in $parts[2].ToCharArray()) { [Ui]::PostMessage($target, 0x0102, [IntPtr][int]$char, 0) | Out-Null }
            Start-Sleep -Milliseconds 300
        }
        'key' {
            $target = [Ui]::FindWindowEx($dialog, [IntPtr]::Zero, $parts[1], $null)
            $log += "key $($parts[1]) $($parts[2])"
            foreach ($key in ($parts[2] -split ',')) {
                [Ui]::PostMessage($target, 0x0100, [IntPtr][int]$key, [IntPtr]1) | Out-Null
                [Ui]::PostMessage($target, 0x0101, [IntPtr][int]$key, [IntPtr][long]3221225473) | Out-Null
                Start-Sleep -Milliseconds 300
            }
        }
        'started' {
            $found = @(Get-CimInstance Win32_Process -Filter "Name='$($parts[1])'" | Where-Object { $_.ProcessId -ne $editor.Id })
            if ($found.Count -eq 0) { $log += "started $($parts[1]): none" }
            foreach ($process in $found) {
                $log += "started $($parts[1]): $($process.CommandLine)"
                Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
            }
        }
        'wait' { Start-Sleep -Seconds ([int]$parts[1]) }
        'describe' { $helper = Helper; if ($helper) { $log += [Ui]::Describe($helper) } else { $log += "no helper" } }
    }
}
Set-Content -Path "out\$Name.steps.txt" -Value $log
$editor.WaitForExit()
Set-Content -Path "out\$Name.exit" -Value $editor.ExitCode
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def fetch_module(archives: Path, name: str) -> bytes:
    """Fetch a pinned public module for the portable and Windows replays."""
    archive, member, _ = MODULES[name]
    url, expected = ARCHIVES[archive]
    path = archives / archive
    limit = 16 << 20
    if not (path.is_file() and path.stat().st_size <= limit and sha256(path.read_bytes()) == expected):
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read(limit + 1)
        if len(data) > limit or sha256(data) != expected:
            raise SystemExit(f"{url}: download exceeds the limit or differs from the pinned archive")
        archives.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    return extract(archives, archive, member)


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
    command = ["--run-hem", module_path(module), "--json", *options]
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
    extract_folder(arguments.archives, *TEMPLUATOR_FOLDER, output)
    dosprog: Path | None = arguments.dosprog
    for name, (url, _, member, expected, path) in DOSPROG.items() if dosprog else []:
        data = (dosprog / member).read_bytes()
        if sha256(data) != expected:
            raise SystemExit(f"{member} does not match the SHA-256 of the module in {url}")
        (output / path).write_bytes(data)
    (output / "window.ps1").write_text(WINDOW_SCRIPT.replace("\n", "\r\n"), encoding="utf-8-sig")
    (output / "click.ps1").write_text(CLICK_SCRIPT.replace("\n", "\r\n"), encoding="utf-8-sig")
    runtimes: Path | None = arguments.runtimes
    if runtimes:
        (output / "rt").mkdir()
        for name, (url, expected, _) in RUNTIMES.items():
            data = (runtimes / name).read_bytes()
            if sha256(data) != expected:
                raise SystemExit(f"{name} does not match the SHA-256 of {url}")
            (output / "rt" / name).write_bytes(data)
        extract_folder(arguments.archives, *PYHIEW_FOLDER, output)
        (output / PY3).mkdir()
        for archive, member, path in RUNTIME_MODULES.values():
            (output / path).write_bytes(extract(arguments.archives, archive, member))
        extract_folder(arguments.archives, *PY3_FOLDER, output / PY3)
        (output / "zlib.bin").write_bytes(ZLIB_INPUT)
    release = arguments.target
    shutil.copyfile(release / "x86_64-pc-windows-msvc/release/hiewbie.exe", output / "hiewbie.exe")
    helper = release / "i686-pc-windows-msvc/release/hiewbie-hem-host.exe"
    shutil.copyfile(helper, output / "hiewbie-hem-host.exe")
    if runtimes:
        shutil.copyfile(output / "hiewbie.exe", output / PY3 / "hiewbie.exe")
        shutil.copyfile(helper, output / PY3 / "hiewbie-hem-host.exe")
    # DSymLoad finds the helper's symbols next to symbols.exe, a copy of the
    # helper, by the name in its debug directory.
    shutil.copyfile(helper.with_name("hiewbie_hem_host.pdb"), output / "hiewbie_hem_host.pdb")
    shutil.copyfile(helper, output / "symbols.exe")
    pe = pe_input()
    (output / "pe.exe").write_bytes(pe)
    (output / "pe-checksum.exe").write_bytes(with_checksum(pe))
    (output / "pe-time.exe").write_bytes(pe)
    (output / "data.bin").write_bytes(bytes(range(256)))
    (output / "orig.bin").write_bytes(original_for_crack())
    (output / "undec.bin").write_bytes(DECORATED + bytes(64 - len(DECORATED)))
    (output / "files.zip").write_bytes(zip_input())
    (output / "boot.iso").write_bytes(iso_input())
    (output / "probe.lib").write_bytes(lib_input())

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
    for name, source in SYSTEM_INPUTS.items():
        lines.append(f"copy /y {source} {name} > nul")
    # The files that the modules write appear in this folder.
    lines.append("dir /b /a-d > out\\files-before.txt")
    for name in INPUTS + tuple(SYSTEM_INPUTS) + tuple(CHANGING_INPUTS) + PROGRAMS:
        lines.append(f"certutil -hashfile {name} SHA256 > out\\before-{name}.txt")
    for name in CHANGING_INPUTS:
        lines.append(f"for %%f in ({name}) do echo %%~tf > out\\time-before-{name}.txt")
    modules = {name: entry[2] for name, entry in MODULES.items()}
    modules.update({name: entry[4] for name, entry in DOSPROG.items()} if dosprog else {})
    modules.update({name: entry[2] for name, entry in RUNTIME_MODULES.items()} if runtimes else {})
    for name, path in modules.items():
        lines.append(f"certutil -hashfile {path.replace('/', chr(92))} SHA256 > out\\module-{name}.txt")
    # A runtime kit runs only the scenarios that need the runtimes.
    plain = SCENARIOS + (DOSPROG_SCENARIOS if dosprog else [])
    for name, module, options, file, copy in [] if runtimes else plain:
        command = ["hiewbie.exe", *scenario_command(module, with_tail(options, pe), file, copy)]
        lines.append(cmd_line(command) + f" > out\\{name}.json 2> out\\{name}.err")
        lines.append(f"echo %errorlevel% > out\\{name}.exit")
        if copy:
            # docker cp cannot copy these files out of a stopped Hyper-V
            # container and stops there; a hex dump in text survives.
            lines.append(f"certutil -f -encodehex out\\{copy} out\\{copy}.hex > nul")
            lines.append(f"del out\\{copy}")
    for name, module, options, file, plan in [] if runtimes else DIALOG_SCENARIOS:
        quoted = ",".join(f"'{part}'" for part in scenario_command(module, options, file, None))
        lines.append("powershell -NoProfile -ExecutionPolicy Bypass -Command "
                     f"\"& C:\\probe\\click.ps1 -Name {name} -Arguments @({quoted}) -Plan '{plan}'\"")
    if runtimes:
        for name in RUNTIMES:
            lines.append(f"certutil -hashfile rt\\{name} SHA256 > out\\runtime-{name}.txt")
        lines += RUNTIME_INSTALL
        for name in RUNTIMES:
            signed = RUNTIME_SIGNED.get(name, f"rt\\{name}")
            lines.append(
                f'powershell -NoProfile -Command "(Get-AuthenticodeSignature {signed}).Status" '
                f"> out\\signature-{name}.txt"
            )
        for name in RUNTIME_INPUTS:
            lines.append(f"certutil -hashfile {name} SHA256 > out\\before-{name}.txt")
        for name, module, options, file, how in RUNTIME_SCENARIOS:
            command = scenario_command(module, options, file, None)
            if how == "window":
                lines.append(window_command(name, command))
            else:
                lines.append(cmd_line(["hiewbie.exe", *command]) + f" > out\\{name}.json 2> out\\{name}.err")
                lines.append(f"echo %errorlevel% > out\\{name}.exit")
        for name, options, file, copy in PY3_SCENARIOS:
            command = [f"{PY3}\\hiewbie.exe", *scenario_command("pyhiew-0.5.1", options, file, copy)]
            lines.append(cmd_line(command) + f" > out\\{name}.json 2> out\\{name}.err")
            lines.append(f"echo %errorlevel% > out\\{name}.exit")
            if copy:
                lines.append(f"certutil -f -encodehex out\\{copy} out\\{copy}.hex > nul")
                lines.append(f"del out\\{copy}")
        for name in DECOMPRESSED_FILES:
            lines.append(f"certutil -hashfile out\\{name} SHA256 > out\\{name}.txt")
        for name in RUNTIME_INPUTS:
            lines.append(f"certutil -hashfile {name} SHA256 > out\\after-{name}.txt")
    for name in INPUTS + tuple(SYSTEM_INPUTS):
        lines.append(f"certutil -hashfile {name} SHA256 > out\\after-{name}.txt")
    for name in [] if runtimes else CHANGING_INPUTS:
        lines.append(f"certutil -f -encodehex {name} out\\after-{name}.hex > nul")
        lines.append(f"for %%f in ({name}) do echo %%~tf > out\\time-after-{name}.txt")
    lines.append("dir /b /a-d > out\\files-after.txt")
    # certutil cannot hash an empty file; the sizes tell those apart.
    lines.append("for %%f in (*) do echo %%~zf %%f>> out\\sizes-after.txt")
    lines.append('for %%f in (*) do certutil -hashfile "%%f" SHA256 > "out\\written-%%f.txt"')
    for name in TEXT_OUTPUTS:
        lines.append(f'if exist "{name}" certutil -f -encodehex "{name}" "out\\text-{name}.hex" > nul')
    lines.append("echo done > out\\done.txt")
    (output / "run.cmd").write_bytes(("\r\n".join(lines) + "\r\n").encode())
    print(output)


def cmd_line(parts: list[str]) -> str:
    """A command line for run.cmd; arguments with spaces keep them in quotes."""
    return " ".join(f'"{part}"' if " " in part else part for part in parts)


def window_command(name: str, command: list[str]) -> str:
    quoted = ",".join(f"'{part}'" for part in command)
    return ("powershell -NoProfile -ExecutionPolicy Bypass -Command "
            f"\"& C:\\probe\\window.ps1 -Name {name} -Arguments @({quoted})\"")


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
    dosprog = all((kit_dir / entry[4]).exists() for entry in DOSPROG.values())
    names = INPUTS + RUNTIME_INPUTS if runtime_kit else INPUTS
    pe = (kit_dir / "pe.exe").read_bytes()
    inputs = {name: (kit_dir / name).read_bytes() for name in names}
    purpose = "Public HEM modules through the native 32-bit hiewbie helper on Windows x64 (WOW64)"
    if dosprog:
        purpose = ("Public and dosprog HEM modules through the native 32-bit hiewbie helper "
                   "on Windows x64 (WOW64)")
    if runtime_kit:
        purpose = ("Public HEM modules that need the Visual C++ 2010 runtime, Python 2.5, 2.7 or 3, "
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
                "pe.exe": "generated PE32 console program with imports, relocations and a tail in .text",
                "symbols.exe": "PE32 copy of the helper built for this run, with its PDB next to it",
                "zlib.bin": "zlib stream of 64 copies of one test line",
                "files.zip": "ZIP with hiewbie.txt stored and lines.txt deflated",
                "boot.iso": "ISO 9660 image with an El Torito catalog in sector 20 and a boot image at RBA 21",
                "probe.lib": "COFF library with both linker members and one i386 object with two symbols",
                "orig.bin": "data.bin with bytes 10, 20 and 30 XORed with 5A",
                "undec.bin": "the decorated name ?probe@@YAHH@Z, then zeros",
            }[name],
            "size": len(data),
            "sha256": local,
            "unchanged": local == before == after,
        }
    for name, source in SYSTEM_INPUTS.items():
        before = certutil_hash(f"before-{name}.txt")
        record["inputs"][name] = {
            "description": f"{source} of the container",
            "sha256": before,
            "unchanged": before == certutil_hash(f"after-{name}.txt"),
        }
    for name, description in [] if runtime_kit else CHANGING_INPUTS.items():
        data = (kit_dir / name).read_bytes()
        changed = decode_hex(f"after-{name}.hex")
        record["inputs"][name] = {
            "description": description,
            "file_time_before": text(f"time-before-{name}.txt").strip(),
            "file_time_after": text(f"time-after-{name}.txt").strip(),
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
    for name, (url, archive_sha256, member, expected, _) in DOSPROG.items() if dosprog else []:
        record["modules"][name] = {
            "archive": url,
            "archive_sha256": archive_sha256,
            "member": member,
            "sha256": certutil_hash(f"module-{name}.txt"),
            "expected_sha256": expected,
        }
    for name, (archive, member, path) in RUNTIME_MODULES.items() if runtime_kit else []:
        record["modules"][name] = {
            "archive": ARCHIVES[archive][0],
            "archive_sha256": ARCHIVES[archive][1],
            "member": member,
            "sha256": certutil_hash(f"module-{name}.txt"),
        }
        if path.startswith(f"{PY3}/"):
            record["modules"][name]["programs_folder"] = PY3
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
        if name in RUNTIME_SIGNED:
            record["runtimes"][name]["signed_file"] = RUNTIME_SIGNED[name]
    scenarios = [(name, module, options, file, None, how) for name, module, options, file, how in RUNTIME_SCENARIOS]
    scenarios += [(name, "pyhiew-0.5.1", options, file, copy, "console") for name, options, file, copy in PY3_SCENARIOS]
    if not runtime_kit:
        plain = SCENARIOS + (DOSPROG_SCENARIOS if dosprog else [])
        scenarios = [(name, module, options, file, copy, None) for name, module, options, file, copy in plain]
        scenarios += [(name, module, options, file, None, "dialog") for name, module, options, file, _ in DIALOG_SCENARIOS]
    for name, module, options, file, copy, how in scenarios:
        stdout = text(f"{name}.json").strip()
        report = json.loads(stdout) if stdout else None
        for exchange in (report or {}).get("exchanges", []):
            lines = exchange.get("text")
            if isinstance(lines, list) and len(lines) > SHOWN_LINES:
                exchange["text"] = lines[:SHOWN_LINES]
                exchange["text_lines"] = len(lines)
        labels = (report or {}).get("labels")
        if isinstance(labels, list) and len(labels) > SHOWN_LABELS:
            report["labels"] = labels[:SHOWN_LABELS]
            report["labels_total"] = len(labels)
        scenario = {
            "name": name,
            "module": module,
            "arguments": with_tail(options, pe),
            "input": file,
            "exit_code": int(text(f"{name}.exit").strip()),
            "stderr": text(f"{name}.err").strip(),
            "report": report,
        }
        if how:
            scenario["console"] = {
                "window": "a console window of the editor's own, as on a desktop",
                "dialog": "a console window of the editor's own, as on a desktop",
                "console": "the console of run.cmd, which has no window",
            }[how]
        if how == "dialog":
            steps = text(f"{name}.steps.txt")
            # Window handles differ between runs; the record says whether a
            # window was found.
            scenario["dialog_steps"] = [
                re.sub(r"^(tree item \d+) \d+", r"\1",
                       re.sub(r" -> (\d+)$", lambda found: " -> not found" if found.group(1) == "0" else " -> found",
                              line))
                for line in steps.splitlines()
                if line.strip()
            ]
            scenario["checks"] = dialog_checks(name, steps, inputs, report)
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
    if not runtime_kit:
        before = set(text("files-before.txt").split("\n"))
        sizes = {name: int(size) for size, name in
                 (line.split(" ", 1) for line in text("sizes-after.txt").split("\n") if " " in line)}
        record["written_files"] = []
        for name in sorted(set(text("files-after.txt").split("\n")) - before - {""}):
            size = sizes[name]
            digest = sha256(b"") if size == 0 else certutil_hash(f"written-{name}.txt")
            entry = {"name": name, "size": size, "sha256": digest}
            # Windows names ignore case: PE_SPLIT announces pe.exe.PE and writes pe.exe.pe.
            shown = [output for output in TEXT_OUTPUTS if output.lower() == name.lower()]
            if shown:
                entry["text"] = decode_hex(f"text-{shown[0]}.hex").decode("latin-1").replace("\r\n", "\n")
            record["written_files"].append(entry)
    for name, writer in DECOMPRESSED_FILES.items() if runtime_kit else []:
        written = certutil_hash(f"{name}.txt")
        record.setdefault("decompressed", []).append({
            "file": f"out\\{name}, written by the Decompress script of {writer}",
            "sha256": written,
            "matches_the_compressed_text": written == sha256(DECOMPRESSED),
        })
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
    making.add_argument("--dosprog", type=Path)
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
