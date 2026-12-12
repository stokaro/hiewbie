#!/usr/bin/env python3
"""Reference run of public HEM modules through the 32-bit Windows helper.

The modules are third-party files that the repository does not redistribute.
`kit` checks the downloaded archives by SHA-256, extracts the modules and
writes a directory with the Windows editor, the helper, generated inputs and
`run.cmd`. Copy that directory to `C:\\probe` on Windows x64, run `run.cmd`,
and copy `C:\\probe\\out` back. `reduce` turns the outputs into one JSON record.

    hem_windows_reference.py kit --archives DIR --target TARGET_DIR --output KIT
    hem_windows_reference.py reduce --kit KIT --outputs OUT --commit SHA --record FILE
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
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
}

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
]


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
]

PROGRAMS = ("hiewbie.exe", "hiewbie-hem-host.exe")
INPUTS = ("data.bin", "pe.exe")


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def extract(archives: Path, archive: str, member: str) -> bytes:
    url, expected = ARCHIVES[archive]
    data = (archives / archive).read_bytes()
    if sha256(data) != expected:
        raise SystemExit(f"{archive} does not match the SHA-256 of {url}")
    with zipfile.ZipFile(archives / archive) as bundle:
        return bundle.read(member)


def kit(arguments: argparse.Namespace) -> None:
    output: Path = arguments.output
    if output.exists():
        shutil.rmtree(output)
    (output / "mods").mkdir(parents=True)
    (output / "out").mkdir()
    for archive, member, path in [entry for entry in MODULES.values()] + EXTRA_FILES:
        (output / path).parent.mkdir(parents=True, exist_ok=True)
        (output / path).write_bytes(extract(arguments.archives, archive, member))
    release = arguments.target
    shutil.copyfile(release / "x86_64-pc-windows-msvc/release/hiewbie.exe", output / "hiewbie.exe")
    helper = release / "i686-pc-windows-msvc/release/hiewbie-hem-host.exe"
    shutil.copyfile(helper, output / "hiewbie-hem-host.exe")
    # A generated PE32 input: a copy of the helper built for this run.
    shutil.copyfile(helper, output / "pe.exe")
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
    for name in INPUTS + PROGRAMS:
        lines.append(f"certutil -hashfile {name} SHA256 > out\\before-{name}.txt")
    for name, (_, _, path) in MODULES.items():
        lines.append(f"certutil -hashfile {path.replace('/', chr(92))} SHA256 > out\\module-{name}.txt")
    for name, module, options, file, copy in SCENARIOS:
        command = ["hiewbie.exe", "--run-hem", MODULES[module][2].replace("/", "\\"), "--json", *options]
        if copy:
            command += ["--extension-copy", f"out\\{copy}"]
        command.append(file)
        lines.append(" ".join(command) + f" > out\\{name}.json 2> out\\{name}.err")
        lines.append(f"echo %errorlevel% > out\\{name}.exit")
        if copy:
            # docker cp cannot always copy these files out of a stopped
            # Hyper-V container; a hex dump in text survives.
            lines.append(f"certutil -f -encodehex out\\{copy} out\\{copy}.hex > nul")
    for name in INPUTS:
        lines.append(f"certutil -hashfile {name} SHA256 > out\\after-{name}.txt")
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

    inputs = {name: (kit_dir / name).read_bytes() for name in INPUTS}
    record = {
        "schema_version": 1,
        "purpose": "Public HEM modules through the native 32-bit hiewbie helper on Windows x64 (WOW64)",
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
        "modules": {},
        "scenarios": [],
        "dynamic_win32_trace": None,
    }
    for name, data in inputs.items():
        local = sha256(data)
        before = certutil_hash(f"before-{name}.txt")
        after = certutil_hash(f"after-{name}.txt")
        record["inputs"][name] = {
            "description": "bytes 00..FF" if name == "data.bin" else "PE32 copy of the helper built for this run",
            "size": len(data),
            "sha256": local,
            "unchanged": local == before == after,
        }
    for name, (archive, member, _) in MODULES.items():
        record["modules"][name] = {
            "archive": ARCHIVES[archive][0],
            "archive_sha256": ARCHIVES[archive][1],
            "member": member,
            "sha256": certutil_hash(f"module-{name}.txt"),
        }
    for name, module, options, file, copy in SCENARIOS:
        stdout = text(f"{name}.json").strip()
        scenario = {
            "name": name,
            "module": module,
            "arguments": options,
            "input": file,
            "exit_code": int(text(f"{name}.exit").strip()),
            "stderr": text(f"{name}.err").strip(),
            "report": json.loads(stdout) if stdout else None,
        }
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
    arguments.record.write_text(json.dumps(record, indent=2) + "\n")
    print(arguments.record)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    making = commands.add_parser("kit")
    making.add_argument("--archives", type=Path, required=True)
    making.add_argument("--target", type=Path, required=True)
    making.add_argument("--output", type=Path, required=True)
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
