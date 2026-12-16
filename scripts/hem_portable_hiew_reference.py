#!/usr/bin/env python3
"""Replay the selected portable HEM profiles in licensed HIEW 8.63.

`kit` writes a self-contained folder with public modules, generated inputs and
the existing ConPTY driver. The operator supplies registered HIEW 8.63; the
kit neither copies nor hashes it. `reduce` keeps only observable results and
compares them with the same independent expectations used by the portable
corpus runner. Raw screens, traces and installation details stay outside the
repository.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import re
import shutil
from dataclasses import dataclass
from pathlib import Path

import hem_corpus as corpus
import hem_windows_reference as reference

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUTPUT = ROOT / "docs/evidence/hem/portable-hiew-comparison.json"
DATA = bytes(range(256))
PE = reference.pe_input()
OVERLAY = b"hiewbie overlay!" * 4
INPUTS = {"data.bin": DATA, "pe.exe": PE, "pe-ovl.exe": PE + OVERLAY}


@dataclass(frozen=True)
class Scenario:
    name: str
    variant: str
    module: str
    input: str
    mode: str
    actions: tuple[str, ...]
    clipboard: bool = False


def block(first: int, last: int) -> tuple[str, ...]:
    """HIEW keys that mark an inclusive block and return to its first byte."""
    def goto(offset: int) -> tuple[str, ...]:
        return ("F5", *f"{offset:X}", "Enter")

    return (*goto(first), "Multiply", *goto(last), "Multiply", *goto(first))


SCENARIOS = (
    Scenario("goto-pe-header", "dosprog-goto", "GOTO.HEM", "pe.exe", "Code",
             ("F11", "Enter", "Home", "Down", "Enter")),
    Scenario("block-xor", "dosprog-block", "BLOCK.HEM", "data.bin", "Hex",
             (*block(0x10, 0x1F), "F11", "Enter", "Home", "Enter", "Tab", "5", "A", "Enter")),
    Scenario("bl-md5", "dosprog-bl-md5", "BL_MD5.HEM", "data.bin", "Hex",
             (*block(0x10, 0x1F), "F11", "Enter", "Escape")),
    Scenario("mbytes2", "dosprog-mbytes2", "MBYTES2.HEM", "data.bin", "Hex",
             (*block(0, 0x3F), "F11", "Enter", "Home", "Enter", "Home", "Enter"), True),
    Scenario("pe-ovl-goto", "dosprog-pe-ovl", "PE_OVL.HEM", "pe-ovl.exe", "Hex",
             ("F5", "0", "Enter", "F11", "Enter", "Home", "Down", "Down", "Down", "Enter")),
    Scenario("pe-ovl-save", "dosprog-pe-ovl", "PE_OVL.HEM", "pe-ovl.exe", "Hex",
             ("F5", "0", "Enter", "F11", "Enter", "Home", "Down", "Down", "Enter",
              "Text=overlay.bin", "Enter")),
    Scenario("pe-ovl-strip", "dosprog-pe-ovl", "PE_OVL.HEM", "pe-ovl.exe", "Hex",
             ("F5", "0", "Enter", "F11", "Enter", "Home", "Enter")),
    Scenario("pe-rwe", "dosprog-pe-rwe", "PE_RWE.HEM", "pe.exe", "Code",
             ("F11", "Enter", "Enter", "Escape")),
    Scenario("pe-tails", "dosprog-pe-tails", "PE_TAILS.HEM", "pe.exe", "Code",
             ("F11", "Enter", "Enter", "Escape")),
    Scenario("pe-hints", "dosprog-pe-hints", "PE_HINTS.HEM", "pe.exe", "Code",
             ("F11", "Enter", "Enter", "Escape")),
    Scenario("pe-aslr", "dosprog-pe-aslr", "PE_ASLR.HEM", "pe.exe", "Code",
             ("F11", "Enter", "Enter", "Escape")),
)


DRIVE_SCRIPT = r"""param([Parameter(Mandatory=$true)][string]$Hiew,
      [string]$Root, [string]$Out)
$ErrorActionPreference = 'Stop'
if (!$Root) { $Root = Split-Path -Parent $MyInvocation.MyCommand.Path }
if (!$Out) { $Out = Join-Path $Root 'out' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class ClipboardProbe {
    [DllImport("user32.dll", SetLastError=true)] static extern bool OpenClipboard(IntPtr window);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern uint EnumClipboardFormats(uint format);
    [DllImport("user32.dll")] static extern IntPtr GetClipboardData(uint format);
    [DllImport("kernel32.dll", SetLastError=true)] static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern UIntPtr GlobalSize(IntPtr memory);
    public static uint[] Formats() {
        var formats = new List<uint>();
        if (!OpenClipboard(IntPtr.Zero)) return formats.ToArray();
        try { for (uint next = EnumClipboardFormats(0); next != 0; next = EnumClipboardFormats(next)) formats.Add(next); }
        finally { CloseClipboard(); }
        return formats.ToArray();
    }
    public static byte[] Bytes(uint format) {
        if (!OpenClipboard(IntPtr.Zero)) return Array.Empty<byte>();
        try {
            var handle = GetClipboardData(format);
            if (handle == IntPtr.Zero) return Array.Empty<byte>();
            var pointer = GlobalLock(handle);
            if (pointer == IntPtr.Zero) return Array.Empty<byte>();
            try {
                ulong size = GlobalSize(handle).ToUInt64();
                if (size > 16 * 1024 * 1024) return Array.Empty<byte>();
                var bytes = new byte[(int)size];
                Marshal.Copy(pointer, bytes, 0, bytes.Length);
                return bytes;
            } finally { GlobalUnlock(handle); }
        } finally { CloseClipboard(); }
    }
}
'@
$shell = (Get-Command powershell.exe).Source
if (Test-Path -LiteralPath $Out) { Remove-Item -LiteralPath $Out -Recurse -Force }
New-Item -ItemType Directory -Force $Out | Out-Null
$plan = Get-Content -Raw -LiteralPath (Join-Path $Root 'plan.json') | ConvertFrom-Json
$results = @()
foreach ($scenario in $plan.scenarios) {
    $work = Join-Path $Root ('work\' + $scenario.name)
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
    New-Item -ItemType Directory -Force $work | Out-Null
    $fixture = Join-Path $work $scenario.input
    Copy-Item -LiteralPath (Join-Path $Root ('inputs\' + $scenario.input)) -Destination $fixture
    [byte[]]$before = [IO.File]::ReadAllBytes($fixture)
    $ini = Join-Path $work 'hiew.ini'
    $hem = Join-Path $Root ('modules\' + $scenario.variant)
    $iniText = "[HiewIni 5.03]`r`nKbdFlush=Off`r`nStartMode=$($scenario.mode)`r`nHemPath=`"$hem`"`r`n"
    [IO.File]::WriteAllText($ini, $iniText, [Text.Encoding]::ASCII)
    $frames = Join-Path $Out ($scenario.name + '.frames.json')
    $trace = Join-Path $Out ($scenario.name + '.trace')
    if ($scenario.clipboard) { [Windows.Forms.Clipboard]::Clear() }
    Set-Location $work; [Environment]::CurrentDirectory = $work
    $status = 'ok'
    try {
        & (Join-Path $Root 'run_conpty.ps1') -Executable $shell -Arguments @(
            '-NoLogo', '-NoProfile', '-File', (Join-Path $Root 'hiew_reference_probe.ps1'),
            '-Binary', $Hiew, '-Fixture', $fixture, '-Actions', ($scenario.actions -join ','),
            '-Arguments', ('/INI=' + $ini), '-Output', $frames
        ) -Trace $trace -Columns 80 -Rows 25 -TimeoutSeconds 180 | Out-Null
    } catch { $status = $_.Exception.Message }
    Set-Location $Root
    [byte[]]$after = [IO.File]::ReadAllBytes($fixture)
    $changed = @()
    for ($index = 0; $index -lt [Math]::Min($before.Length, $after.Length); ++$index) {
        if ($before[$index] -ne $after[$index]) {
            $changed += [ordered]@{ offset = ('{0:X}' -f $index); before = ('{0:X2}' -f $before[$index]);
                                    after = ('{0:X2}' -f $after[$index]) }
        }
    }
    # Keep the exact legacy format too. Get-Clipboard asks Windows to
    # synthesize text from CF_TEXT/CF_OEMTEXT, while the raw bytes prove what
    # the module actually published without depending on managed conversion.
    $formats = if ($scenario.clipboard) { @([ClipboardProbe]::Formats()) } else { @() }
    $rawFormat = @($formats | Where-Object { $_ -in 13, 1, 7 } | Select-Object -First 1)
    $raw = if ($rawFormat.Count) { [ClipboardProbe]::Bytes([uint32]$rawFormat[0]) } else { [byte[]]@() }
    $clip = if ($scenario.clipboard) { [string](Get-Clipboard -Raw) } else { $null }
    $overlayPath = Join-Path $work 'overlay.bin'
    $savedOverlay = if (Test-Path -LiteralPath $overlayPath) { Get-Item -LiteralPath $overlayPath } else { $null }
    $results += [ordered]@{
        name = $scenario.name; status = $status; input = $scenario.input
        input_before = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Root ('inputs\' + $scenario.input))).Hash.ToLowerInvariant()
        input_after = (Get-FileHash -Algorithm SHA256 -LiteralPath $fixture).Hash.ToLowerInvariant()
        size_after = $after.Length; changed = $changed; clipboard = $clip
        clipboard_formats = $formats; clipboard_format = $(if ($rawFormat.Count) { $rawFormat[0] } else { $null })
        clipboard_base64 = $(if ($raw.Length) { [Convert]::ToBase64String($raw) } else { $null })
        saved_size = $(if ($savedOverlay) { $savedOverlay.Length } else { $null })
        saved_sha256 = $(if ($savedOverlay) { (Get-FileHash -Algorithm SHA256 -LiteralPath $overlayPath).Hash.ToLowerInvariant() } else { $null })
        frames = Split-Path -Leaf $frames
    }
}
[ordered]@{ schema_version = 1; product = 'HIEW 8.63, registered'; scenarios = $results } |
    ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 (Join-Path $Out 'summary.json')
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def manifest_variants() -> dict[str, dict]:
    document = json.loads(corpus.MANIFEST.read_text(encoding="utf-8"))
    return {variant["id"]: variant for variant in document["variants"]}


def module_entry(variant: dict) -> dict:
    entries = [entry for entry in variant["files"] if entry.get("kind") == "module"]
    if len(entries) != 1:
        raise SystemExit(f"{variant['id']}: expected one module file")
    return entries[0]


def make_kit(arguments: argparse.Namespace) -> None:
    variants = manifest_variants()
    output: Path = arguments.output
    if output.exists():
        shutil.rmtree(output)
    (output / "inputs").mkdir(parents=True)
    for name, data in INPUTS.items():
        (output / "inputs" / name).write_bytes(data)
    rows = []
    scenarios = [scenario for scenario in SCENARIOS
                 if not arguments.only or scenario.name in arguments.only]
    if arguments.only and len(scenarios) != len(arguments.only):
        raise SystemExit("unknown or repeated scenario in --only")
    for scenario in scenarios:
        variant = variants[scenario.variant]
        entry = module_entry(variant)
        source = arguments.cache / "variants" / scenario.variant / entry["path"]
        if not source.is_file() or sha256(source.read_bytes()) != entry["sha256"]:
            raise SystemExit(f"{scenario.variant}: prepared module is missing or changed")
        folder = output / "modules" / scenario.variant
        folder.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, folder / scenario.module)
        rows.append({
            "name": scenario.name,
            "variant": scenario.variant,
            "module": scenario.module,
            "module_sha256": entry["sha256"],
            "input": scenario.input,
            "mode": scenario.mode,
            "actions": list(scenario.actions),
            "clipboard": scenario.clipboard,
        })
    (output / "plan.json").write_text(json.dumps({"schema_version": 1, "scenarios": rows}, indent=2) + "\n")
    (output / "drive.ps1").write_text(DRIVE_SCRIPT.replace("\n", "\r\n"), encoding="utf-8")
    for name in ("hiew_reference_probe.ps1", "run_conpty.ps1"):
        shutil.copyfile(Path(__file__).resolve().parent / name, output / name)
    print(f"wrote {len(rows)} scenarios to {output}")


def screens(outputs: Path, entry: dict) -> list[str]:
    path = outputs / entry["frames"]
    document = json.loads(path.read_text(encoding="utf-8-sig"))
    return [frame.get("screen", "") for frame in document.get("frames", [])]


def top_address(items: list[str]) -> str | None:
    for screen in reversed(items):
        first = screen.split("\n", 1)[0]
        match = re.search(r"\.([0-9A-F]{8,16})\u2502", first)
        if match:
            return match.group(1).lstrip("0") or "0"
    return None


def top_hex_offset(items: list[str]) -> str | None:
    """The first visible Hex row in the final reference frame."""
    for screen in reversed(items):
        match = re.search(r"(?m)^.{0,3}([0-9A-F]{8}):", screen)
        if match:
            return match.group(1).lstrip("0") or "0"
    return None


def c_bytes(text: str) -> bytes:
    body = text[text.find("{") + 1:text.rfind("}")] if "{" in text and "}" in text else text
    return bytes(int(token, 16) for token in re.findall(r"0x([0-9A-Fa-f]{2})\b", body))


def clipboard_text(entry: dict) -> str:
    encoded = entry.get("clipboard_base64")
    if not encoded:
        return entry.get("clipboard") or ""
    data = base64.b64decode(encoded)
    if entry.get("clipboard_format") == 13:
        return data.decode("utf-16-le", "replace").split("\0", 1)[0]
    return data.split(b"\0", 1)[0].decode("latin-1", "replace")


def result(entry: dict, output: Path) -> dict:
    items = screens(output, entry)
    before = INPUTS[entry["input"]]
    common = {
        "status": entry["status"],
        "input_before": entry["input_before"],
        "input_after": entry["input_after"],
    }
    if entry["name"] == "goto-pe-header":
        shown = top_address(items)
        common.update(offset={"address": shown, "expected": "400080"},
                      matches=entry["input_after"] == sha256(before) and shown == "400080")
    elif entry["name"] == "block-xor":
        expected = DATA[:0x10] + bytes(byte ^ 0x5A for byte in DATA[0x10:0x20]) + DATA[0x20:]
        changed = entry.get("changed") or []
        expected_changed = [{"offset": f"{offset:X}", "before": f"{DATA[offset]:02X}",
                             "after": f"{DATA[offset] ^ 0x5A:02X}"} for offset in range(0x10, 0x20)]
        common.update(changed=changed, expected_after=sha256(expected),
                      matches=entry["input_after"] == sha256(expected) and changed == expected_changed)
    elif entry["name"] == "bl-md5":
        expected = hashlib.md5(DATA[0x10:0x20]).hexdigest().upper()
        shown = any(expected in screen.upper() for screen in items)
        common.update(digest=expected if shown else None, expected_digest=expected,
                      matches=entry["input_after"] == sha256(before) and shown)
    elif entry["name"] == "mbytes2":
        copied = c_bytes(clipboard_text(entry))
        common.update(clipboard_values=len(copied), clipboard_sha256=sha256(copied),
                      expected_sha256=sha256(DATA[:0x40]), clipboard_formats=entry.get("clipboard_formats") or [],
                      matches=copied == DATA[:0x40])
    elif entry["name"] == "pe-ovl-goto":
        shown = top_hex_offset(items)
        common.update(offset={"address": shown, "expected": "E00"},
                      matches=entry["input_after"] == sha256(before)
                      and entry["size_after"] == len(before) and shown == "E00")
    elif entry["name"] == "pe-ovl-save":
        common.update(saved_size=entry.get("saved_size"), saved_sha256=entry.get("saved_sha256"),
                      expected_sha256=sha256(OVERLAY),
                      matches=entry["input_after"] == sha256(before)
                      and entry["size_after"] == len(before)
                      and entry.get("saved_size") == len(OVERLAY)
                      and entry.get("saved_sha256") == sha256(OVERLAY))
    elif entry["name"] == "pe-ovl-strip":
        common.update(size_after=entry["size_after"], expected_size=len(PE),
                      expected_sha256=sha256(PE),
                      matches=entry["size_after"] == len(PE)
                      and entry["input_after"] == sha256(PE))
    elif entry["name"] == "pe-rwe":
        expected = bytearray(PE)
        changed = []
        for section in range(4):
            at = 0x19F + 40 * section
            changed.append({"offset": f"{at:X}", "before": f"{expected[at]:02X}",
                            "after": "FF"})
            expected[at] = 0xFF
        dialogs = {
            "confirmation": any("PE_RWE.HEM v.1.0 (c).SVD." in screen
                                and "set all PE sections for r/w/e" in screen for screen in items),
            "success": any("All Ok" in screen
                           and "All PE sections corrected for r/w/e" in screen for screen in items),
        }
        common.update(changed=entry.get("changed") or [], expected_after=sha256(expected),
                      dialogs=dialogs,
                      matches=entry["input_after"] == sha256(expected)
                      and entry.get("changed") == changed and all(dialogs.values()))
    elif entry["name"] == "pe-tails":
        expected = bytearray(PE)
        for section in range(4):
            at = 0x180 + 40 * section
            expected[at:at + 4] = PE[at + 8:at + 12]
        changed = [{"offset": f"{at:X}", "before": f"{PE[at]:02X}",
                    "after": f"{expected[at]:02X}"}
                   for at in range(len(PE)) if PE[at] != expected[at]]
        dialogs = {
            "confirmation": any("PE_TAILS.HEM v.1.0 (c).SVD." in screen
                                and "set all PE sections for no tails" in screen for screen in items),
            "success": any("All Ok" in screen
                           and "All PE sections corrected for no tails" in screen for screen in items),
        }
        common.update(changed=entry.get("changed") or [], expected_after=sha256(expected),
                      dialogs=dialogs,
                      matches=entry["input_after"] == sha256(expected)
                      and entry.get("changed") == changed and all(dialogs.values()))
    elif entry["name"] == "pe-hints":
        # These are export indices from the independently inspected Windows
        # Server 2022 kernel32.dll used by the native corpus run. They are
        # deliberately different from the portable shim's export indices.
        native = json.loads((ROOT / "docs/evidence/hem/corpus-results/windows-x64-hyperv.json")
                            .read_text(encoding="utf-8"))
        hints = native["environment"]["import_hints"]
        places = {"ExitProcess": 0x860, "GetModuleHandleA": 0x86E}
        expected = bytearray(PE)
        for name, at in places.items():
            expected[at:at + 2] = int(hints[name]).to_bytes(2, "little")
        changed = [{"offset": f"{at:X}", "before": f"{PE[at]:02X}",
                    "after": f"{expected[at]:02X}"}
                   for at in range(len(PE)) if PE[at] != expected[at]]
        dialogs = {
            "confirmation": any("PE_HINTS.HEM v.1.0 (c).SVD." in screen
                                and "Correct all import hints" in screen for screen in items),
            "success": any("All Ok" in screen
                           and "Import hints corrected" in screen for screen in items),
        }
        common.update(changed=entry.get("changed") or [], expected_after=sha256(expected),
                      import_hints=hints, dialogs=dialogs,
                      matches=entry["input_after"] == sha256(expected)
                      and entry.get("changed") == changed and all(dialogs.values()))
    elif entry["name"] == "pe-aslr":
        at = int.from_bytes(PE[0x3C:0x40], "little") + 22
        expected = bytearray(PE)
        flags = int.from_bytes(expected[at:at + 2], "little") | 1
        expected[at:at + 2] = flags.to_bytes(2, "little")
        changed = [{"offset": f"{offset:X}", "before": f"{PE[offset]:02X}",
                    "after": f"{expected[offset]:02X}"}
                   for offset in range(len(PE)) if PE[offset] != expected[offset]]
        dialogs = {
            "confirmation": any("PE_ASLR.HEM v.1.0 (c).SVD." in screen
                                and "set \"Relocations Stripped\" flag" in screen for screen in items),
            "success": any("All Ok" in screen
                           and "Relocations Stripped\" flag is set" in screen for screen in items),
        }
        common.update(changed=entry.get("changed") or [], expected_after=sha256(expected),
                      dialogs=dialogs,
                      matches=entry["input_after"] == sha256(expected)
                      and entry.get("changed") == changed and all(dialogs.values()))
    else:  # pragma: no cover - every scenario is handled above
        raise AssertionError(entry["name"])
    common["matches"] = bool(common["matches"] and entry["status"] == "ok")
    return common


def reduce(arguments: argparse.Namespace) -> None:
    plan = json.loads((arguments.kit / "plan.json").read_text(encoding="utf-8"))
    summary = json.loads((arguments.outputs / "summary.json").read_text(encoding="utf-8-sig"))
    observed = {entry["name"]: entry for entry in summary["scenarios"]}
    results = []
    modules = {}
    for row in plan["scenarios"]:
        entry = observed.get(row["name"])
        if entry is None:
            raise SystemExit(f"missing result for {row['name']}")
        modules[row["variant"]] = {"file": row["module"], "sha256": row["module_sha256"]}
        results.append({"name": row["name"], "variant": row["variant"],
                        "actions": row["actions"], **result(entry, arguments.outputs)})
    record = {
        "schema_version": 1,
        "purpose": "Selected portable HEM profiles replayed in licensed HIEW 8.63",
        "reproduction": "scripts/hem_portable_hiew_reference.py",
        "reference": {
            "product": "HIEW 8.63, registered",
            "host": arguments.host,
            "terminal": "ConPTY, 80x25",
            "privacy": "the HIEW executable, license and their fingerprints are not retained",
        },
        "modules": modules,
        "inputs": {name: {"size": len(data), "sha256": sha256(data)} for name, data in INPUTS.items()},
        "scenarios": results,
    }
    arguments.output.parent.mkdir(parents=True, exist_ok=True)
    arguments.output.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    for entry in results:
        print(f"{entry['name']:20} {'matches' if entry['matches'] else 'DIFFERS'}")
    if not all(entry["matches"] for entry in results):
        raise SystemExit("one or more HIEW reference scenarios differed")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    making = commands.add_parser("kit")
    making.add_argument("--cache", type=Path, default=corpus.CACHE)
    making.add_argument("--output", type=Path, required=True)
    making.add_argument("--only", action="append", choices=[scenario.name for scenario in SCENARIOS])
    reducing = commands.add_parser("reduce")
    reducing.add_argument("--kit", type=Path, required=True)
    reducing.add_argument("--outputs", type=Path, required=True)
    reducing.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    reducing.add_argument("--host", default="Windows Server 2022, Hyper-V isolated container")
    arguments = parser.parse_args()
    if arguments.command == "kit":
        make_kit(arguments)
    else:
        reduce(arguments)


if __name__ == "__main__":
    main()
