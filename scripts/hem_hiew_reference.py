#!/usr/bin/env python3
"""Replay HEM reference scenarios in licensed HIEW 8.63 and compare the results.

`kit` reads the helper's reference record and the kit that produced it, and
writes a kit for a Windows host that has HIEW 8.63. For each selected scenario
it copies the generated input and the module, and turns the scenario into HIEW
keys: the start mode, the block, the cursor and the answers the record gives.
`drive.ps1` runs each scenario in its own folder with its own INI, through
`hiew_reference_probe.ps1` in a ConPTY.

`reduce` compares what HIEW did with the helper's record: the bytes of the
input afterward, the files the module wrote, the cursor offset after the module
and whether HIEW showed the texts the helper reported. The helper ran in
C:\\probe, so the scenario folder's path reads as C:\\probe\\ before texts and
written files are compared. The record keeps only those results and the hashes
of generated files. Screens, traces and anything about the HIEW installation
stay on the host.

The operator supplies HIEW; nothing here copies, hashes or packages it.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import struct
from pathlib import Path

# Scenarios of windows-helper-reference.json replayed in HIEW. Each one needs
# only keys: no dialog of the module's own, no raw disk and no runtime that the
# HEM folder alone does not carry.
SCENARIOS = [
    "xor",
    "xor-cancel",
    "add-block",
    "sub-block",
    "pe-entry",
    "pe-entry-declined",
    "pe-entry-read-only",
    "pe-win9x",
    "sample1",
    "sample1-sample2",
    "sample3-sum",
    "sample3-end",
    "hashes",
    "copyas",
    "kiewtai-pe",
    "calcluator",
    "peverify",
    "names-pe-map",
    "where-comes-from",
    "pe-sniffer",
    "loadmapex",
    "checksum-adjust",
    "mbytes2csrc",
    "mbytes2",
    "keyhelp",
    "filewalker-zip",
    "eltorito-iso",
    "libview-lib",
    "verinfox-dll",
    "mapandjump-small",
    "base64",
    "bl-file",
    "crack",
    "locate",
    "pe-split",
    "pe-time",
    "pe-tail",
]

# Scenarios HIEW cannot run the same way. The run still shows what HIEW does.
NOT_COMPARABLE = {
    "pe-entry-read-only": "HIEW 8.63 has no read-only session like --read-only; the run sets the "
                          "file's read-only attribute instead",
}

# Files a scenario needs next to its input, from the helper's kit.
EXTRA_INPUTS = {
    "crack": ["orig.bin"],
}

# Files a module loads from the program folder: the helper's kit has them next
# to hiewbie.exe, so HIEW gets them next to hiew32.exe for the run.
PROGRAM_EXTRAS = {
    "calcluator": ["HiewLua.dll"],
    "pe-sniffer": ["PESniffer.dll", "Signs.txt"],
}

# Inputs the helper's kit took from Windows itself.
SYSTEM_INPUTS = {"ver.dll": r"%SystemRoot%\SysWOW64\version.dll"}

MODES = {"text": "Text", "hex": "Hex", "code": "Code"}

KEYS = {"Enter": "Enter", "Esc": "Escape", "": "Escape", "F2": "F2", "F12": "F12",
        "y": "y", "n": "n", "Y": "Y", "N": "N"}

HELPER_FOLDER = "C:\\probe\\"

DRIVE_SCRIPT = r"""param([string]$Hiew, [string]$Plan, [string]$Out)
# Runs each plan line, name|input|start mode|actions|extras, in its own folder
# with an INI whose HemPath names the scenario's module folder. Extras, split by
# ';', are 'readonly', 'copy:<file>' from inputs into the scenario folder,
# 'program:<file>' from inputs next to HIEW for the run, and 'system:<path>'
# for the input itself. {work} in a Text= action names the scenario folder.
# Files the module leaves next to HIEW move into the scenario folder. Every file
# of the scenario folder is copied to <out>\written\<name> for the comparison.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$shell = (Get-Command powershell.exe).Source
$hiewFolder = Split-Path -Parent (Resolve-Path -LiteralPath $Hiew).Path
New-Item -ItemType Directory -Force $Out | Out-Null
foreach ($line in Get-Content -LiteralPath $Plan) {
    if (!$line.Trim() -or $line.StartsWith('#')) { continue }
    $name, $file, $mode, $actions, $extras = $line.Split('|')
    $work = Join-Path $root "work\$name"
    if (Test-Path $work) { Remove-Item -Recurse -Force $work }
    New-Item -ItemType Directory -Force $work | Out-Null
    $fixture = Join-Path $work $file
    $readOnly = $false
    $captureClipboard = $false
    $placed = @()
    foreach ($extra in @($extras -split ';' | Where-Object { $_ })) {
        if ($extra -eq 'readonly') { $readOnly = $true }
        elseif ($extra -eq 'clipboard') { $captureClipboard = $true }
        elseif ($extra.StartsWith('program:')) {
            $target = Join-Path $hiewFolder $extra.Substring(8)
            if (Test-Path -LiteralPath $target) { throw "$target exists; the kit does not replace it" }
            Copy-Item (Join-Path $root ('inputs\' + $extra.Substring(8))) $target
            $placed += $target
        }
        elseif ($extra.StartsWith('copy:')) { Copy-Item (Join-Path $root ('inputs\' + $extra.Substring(5))) $work }
        elseif ($extra.StartsWith('system:')) { Copy-Item ([Environment]::ExpandEnvironmentVariables($extra.Substring(7))) $fixture }
    }
    if (!(Test-Path -LiteralPath $fixture)) { Copy-Item (Join-Path $root "inputs\$file") $fixture }
    if ($readOnly) { (Get-Item -LiteralPath $fixture).IsReadOnly = $true }
    $inputHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $fixture).Hash.ToLowerInvariant()
    $ini = Join-Path $root "ini\$name.ini"
    $hem = Join-Path $root "modules\$name"
    New-Item -ItemType Directory -Force (Split-Path -Parent $ini) | Out-Null
    $text = "[HiewIni 5.03]`r`nKbdFlush=Off`r`nStartMode=$mode`r`nHemPath=`"$hem`"`r`n"
    [IO.File]::WriteAllText($ini, $text, [Text.Encoding]::ASCII)
    $before = @(Get-ChildItem -LiteralPath $hiewFolder -File | ForEach-Object { $_.Name })
    $json = Join-Path $Out "$name.frames.json"
    if ($captureClipboard) { Set-Clipboard -Value 'HIEWBIE_ORACLE_SENTINEL' }
    Set-Location $work; [Environment]::CurrentDirectory = $work
    $status = 'ok'
    # run_conpty preserves argument boundaries; embedded quotes become part of HIEW's filename.
    try {
        $probeArguments = @('-NoLogo', '-NoProfile', '-File',
            (Join-Path $root 'hiew_reference_probe.ps1'), '-Binary', $Hiew, '-Fixture', $fixture,
            '-Actions', $actions.Replace('{work}', $work + '\'), '-Arguments', ('/INI=' + $ini), '-Output', $json)
        if ($captureClipboard) { $probeArguments += '-CaptureClipboard' }
        & (Join-Path $root 'run_conpty.ps1') -Executable $shell -Arguments $probeArguments `
            -Trace (Join-Path $Out "$name.trace") -Columns 80 -Rows 25 -TimeoutSeconds 180 | Out-Null
    } catch { $status = $_.Exception.Message }
    if ($captureClipboard -and $status -eq 'ok') {
        $livePath = $json + '.clipboard-live.json'
        if (!(Test-Path -LiteralPath $livePath)) {
            $status = 'live clipboard capture missing'
        } else {
            try {
                $live = Get-Content -Raw -LiteralPath $livePath | ConvertFrom-Json
                if (!$live.process_alive -or !$live.text -or $live.text -eq 'HIEWBIE_ORACLE_SENTINEL') {
                    $status = 'live clipboard text missing while reference was running'
                }
            } catch { $status = "live clipboard capture unreadable: $($_.Exception.Message)" }
        }
    }
    Set-Location $root
    foreach ($target in $placed) { Remove-Item -LiteralPath $target }
    foreach ($left in Get-ChildItem -LiteralPath $hiewFolder -File) {
        if ($before -notcontains $left.Name) { Move-Item -LiteralPath $left.FullName (Join-Path $work $left.Name) }
    }
    if ($readOnly) { (Get-Item -LiteralPath $fixture).IsReadOnly = $false }
    $written = Join-Path $Out "written\$name"
    $files = @(Get-ChildItem -File -Recurse $work | ForEach-Object {
        $relative = $_.FullName.Substring($work.Length + 1)
        $target = Join-Path $written $relative
        New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
        Copy-Item -LiteralPath $_.FullName $target
        [ordered]@{ name = $relative; size = $_.Length
                    sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant() } })
    [ordered]@{ name = $name; status = $status; work = $work + '\'; input_before = $inputHash; files = $files } |
        ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $Out "$name.files.json")
    Write-Host "$name $status"
}
"""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def option(arguments: list[str], name: str) -> str | None:
    for index, argument in enumerate(arguments[:-1]):
        if argument == name:
            return arguments[index + 1]
    return None


def options(arguments: list[str], name: str) -> list[str]:
    return [arguments[index + 1] for index, argument in enumerate(arguments[:-1]) if argument == name]


def goto(offset: int) -> list[str]:
    """F5, the offset in hexadecimal and Enter."""
    return ["F5", *f"{offset:X}", "Enter"]


def answer_keys(service: str, answer: str, offered: list[str]) -> list[str]:
    """The keys that give a module the answer the helper gave it."""
    if answer in KEYS and not (service == "Menu" and answer.isdigit()):
        return [KEYS[answer]]
    if service == "Menu" and answer.isdigit():
        return ["Home", *["Down"] * (int(answer) - 1), "Enter"]
    if service == "GetStringDual" and answer.startswith("hex:"):
        return ["Tab", *answer[4:].upper(), "Enter"]
    if service in ("GetString", "GetFilename") and answer.startswith("text:"):
        text = answer[5:]
        if offered and offered[0] == text:
            return ["Enter"]
        return [f"Text={text.replace(HELPER_FOLDER, '{work}')}", "Enter"]
    raise SystemExit(f"no keys for {service} answer {answer!r}")


def plan(scenario: dict) -> tuple[str, list[str]]:
    """The start mode and the keys of one scenario."""
    arguments = scenario["arguments"]
    mode = MODES[option(arguments, "--mode") or "hex"]
    keys: list[str] = []
    cursor = int(option(arguments, "--offset") or "0", 16)
    block = option(arguments, "--extension-block")
    if block:
        # --extension-block also puts the cursor at the start of the block.
        start, end = (int(part, 16) for part in block.split(":"))
        keys += goto(start) + ["Multiply"] + goto(end - 1) + ["Multiply"]
        cursor = start
    keys += goto(cursor)
    keys += ["F11", "Enter"]
    # A Break answer goes to the module's key poll, not to a question; in HIEW
    # Esc is that key.
    answers = options(arguments, "--hem-answer")
    for exchange in (scenario["report"] or {}).get("exchanges", []):
        while answers and answers[0] == "Break":
            keys.append("Escape")
            answers.pop(0)
        answer = exchange.get("answer") or ""
        if answers and answers[0] == answer:
            answers.pop(0)
        keys += answer_keys(exchange["service"], answer, exchange.get("text") or [])
    keys += ["Escape" for answer in answers if answer == "Break"]
    return mode, keys


def extras(scenario: dict) -> list[str]:
    items = [f"copy:{name}" for name in EXTRA_INPUTS.get(scenario["name"], [])]
    items += [f"program:{name}" for name in PROGRAM_EXTRAS.get(scenario["name"], [])]
    if scenario["input"] in SYSTEM_INPUTS:
        items.append("system:" + SYSTEM_INPUTS[scenario["input"]])
    if "--read-only" in scenario["arguments"]:
        items.append("readonly")
    if scenario["name"] == "mbytes2":
        items.append("clipboard")
    return items


def module_files(reference_kit: Path, scenario: dict) -> list[Path]:
    """The module, its settings, any peer and the files it loads, from the helper's kit."""
    module = scenario["report"]["module"]["path"]
    paths = [reference_kit / module, *(reference_kit / peer for peer in options(scenario["arguments"], "--hem-peer"))]
    files = []
    for path in paths:
        path = Path(str(path).replace("\\", "/"))
        files.append(path)
        settings = path.with_suffix(".ini")
        if settings.exists():
            files.append(settings)
    return files


def make_kit(arguments: argparse.Namespace) -> None:
    record = json.loads(arguments.record.read_text(encoding="utf-8"))
    scenarios = {scenario["name"]: scenario for scenario in record["scenarios"]}
    output: Path = arguments.output
    if output.exists():
        shutil.rmtree(output)
    (output / "inputs").mkdir(parents=True)
    lines = []
    for name in arguments.scenario or SCENARIOS:
        if name not in SCENARIOS:
            raise SystemExit(f"{name} is not a scenario this script replays")
        scenario = scenarios[name]
        names = [*EXTRA_INPUTS.get(name, []), *PROGRAM_EXTRAS.get(name, [])]
        if scenario["input"] not in SYSTEM_INPUTS:
            source = arguments.reference_kit / scenario["input"]
            if sha256(source.read_bytes()) != record["inputs"][scenario["input"]]["sha256"]:
                raise SystemExit(f"{scenario['input']} in the kit is not the input of the record")
            names = [scenario["input"], *names]
        for extra in names:
            shutil.copy(arguments.reference_kit / extra, output / "inputs" / extra)
        folder = output / "modules" / name
        folder.mkdir(parents=True)
        for path in module_files(arguments.reference_kit, scenario):
            shutil.copy(path, folder / path.name)
        mode, keys = plan(scenario)
        if any("," in key or "|" in key for key in keys):
            raise SystemExit(f"{name}: an answer has a character the plan uses as a separator")
        lines.append("|".join([name, scenario["input"], mode, ",".join(keys), ";".join(extras(scenario))]))
    (output / "plan.txt").write_text("\r\n".join(lines) + "\r\n", encoding="ascii")
    (output / "drive.ps1").write_text(DRIVE_SCRIPT.replace("\n", "\r\n"), encoding="utf-8")
    scripts = Path(__file__).resolve().parent
    for script in ("hiew_reference_probe.ps1", "run_conpty.ps1"):
        shutil.copy(scripts / script, output / script)
    print(f"{len(lines)} scenarios in {output}")


def as_helper(text: str, work: str) -> str:
    """Text with the scenario folder written as the helper's folder."""
    return re.sub(re.escape(work), lambda _: HELPER_FOLDER, text, flags=re.IGNORECASE) if work else text


# HIEW ends a menu line that is wider than its frame with this mark.
CLIPPED = "\u25ba"


def visible(line: str, screens: list[str]) -> bool:
    """Whether a text line appears on a screen, as far as its frame shows it."""
    text = " ".join(line.split())
    if not text:
        return True
    prefix = text[:56]
    if any(prefix in " ".join(screen.split()) for screen in screens):
        return True
    for screen in screens:
        for row in screen.split("\n"):
            for cell in row.split("\u2551"):
                if cell.endswith(CLIPPED):
                    shown = " ".join(cell[:-1].split())
                    if len(shown) >= 16 and text.startswith(shown):
                        return True
    return False


def missing_lines(lines: list[str], screens: list[str]) -> tuple[list[str], int]:
    """The lines HIEW did not show, and how many follow the last line it showed.

    A list longer than its frame shows only the rows the keys scrolled to, so
    the rows after the last one shown were not reached rather than missing.
    """
    shown = [visible(line, screens) for line in lines]
    # A short line such as a brace also matches other rows, so it does not
    # show how far the list scrolled.
    last = max((index for index, seen in enumerate(shown) if seen and len(lines[index].strip()) >= 8), default=-1)
    unreached = len(lines) - last - 1 if last >= 10 else 0
    return [line for line, seen in zip(lines[:len(lines) - unreached], shown) if not seen], unreached


def pe_address(data: bytes, offset: int) -> int | None:
    """The virtual address HIEW shows for a file offset of a PE image."""
    try:
        header = struct.unpack_from("<I", data, 0x3C)[0]
        if data[header:header + 4] != b"PE\0\0":
            return None
        sections, optional_size = struct.unpack_from("<H12xH", data, header + 6)
        optional = header + 24
        magic = struct.unpack_from("<H", data, optional)[0]
        base = struct.unpack_from("<I", data, optional + 28)[0] if magic == 0x10B else \
            struct.unpack_from("<Q", data, optional + 24)[0]
        table = optional + optional_size
        for index in range(sections):
            _, virtual, raw_size, raw = struct.unpack_from("<4I", data, table + index * 40 + 8)
            if raw <= offset < raw + raw_size:
                return base + virtual + offset - raw
    except struct.error:
        return None
    return None


def header_offset(screen: str) -> tuple[str, bool] | None:
    """The address in the top line of a screen and whether HIEW shows it as a local address."""
    match = re.search(r"(\.?)([0-9A-F]{8,16})\u2502", screen.split("\n", 1)[0])
    if not match:
        return None
    return match.group(2).lstrip("0") or "0", match.group(1) == "."


def compare(scenario: dict, record: dict, frames: dict, files: dict, kit: Path, outputs: Path) -> dict:
    report = scenario["report"] or {}
    work = files.get("work", "")
    screens = [as_helper(frame["screen"], work) for frame in frames.get("frames", []) if "screen" in frame]
    produced = {entry["name"]: entry for entry in files.get("files", [])}
    source = record["inputs"][scenario["input"]]["sha256"]
    result: dict = {"hiew_status": files.get("status")}
    if files.get("input_before") and files["input_before"] != source:
        result["input_differs_from_helper"] = True
    after = produced.get(scenario["input"], {}).get("sha256")
    expected = (scenario.get("copy") or {}).get("sha256") or source
    if report.get("file_changed"):
        # The module wrote the file itself; the record keeps the bytes afterward.
        expected = record["inputs"][scenario["input"]].get("after_sha256")
    result["input_after"] = {"sha256": after, "changed": after != files.get("input_before", source),
                             "same_as_helper": after == expected}
    texts = []
    for exchange in report.get("exchanges", []):
        lines = [line for line in [exchange.get("title") or "", *(exchange.get("text") or [])] if line.strip()]
        missing, unreached = missing_lines(lines, screens)
        entry = {"service": exchange["service"], "lines": len(lines),
                 "shown": len(lines) - len(missing) - unreached, "missing": missing[:5]}
        if unreached:
            entry["not_scrolled_to"] = unreached
        texts.append(entry)
    result["texts"] = texts
    if report.get("set_offset") is not None:
        # The last screen before the probe's closing keys shows where the module left the cursor.
        shown = header_offset(screens[-1]) if screens else None
        helper = report["set_offset"].upper()
        entry = {"helper": helper, "hiew": shown[0] if shown else None}
        if shown and shown[1]:
            address = pe_address((kit / "inputs" / scenario["input"]).read_bytes(), int(helper, 16))
            entry["helper_address"] = f"{address:X}" if address is not None else None
            entry["same"] = entry["helper_address"] == shown[0]
        else:
            entry["same"] = bool(shown) and shown[0] == helper
        result["offset"] = entry
    written = {entry["name"]: entry for entry in record.get("written_files", [])}
    folder = outputs / "written" / scenario["name"]
    inputs = {scenario["input"], *EXTRA_INPUTS.get(scenario["name"], [])}
    others = []
    for name, entry in sorted(produced.items()):
        if name in inputs:
            continue
        data = (folder / name).read_bytes() if (folder / name).exists() else b""
        normalized = re.sub(re.escape(work.encode("ascii")), lambda _: HELPER_FOLDER.encode("ascii"), data,
                            flags=re.IGNORECASE) if work else data
        others.append({"name": name, "size": entry["size"], "sha256": entry["sha256"],
                       "sha256_as_helper": sha256(normalized),
                       "same_as_helper": written.get(name, {}).get("sha256") == sha256(normalized)})
    if others:
        result["written"] = others
    agrees = result["input_after"]["same_as_helper"] and not result.get("input_differs_from_helper")
    agrees = agrees and not any(text["missing"] for text in texts)
    agrees = agrees and result.get("offset", {}).get("same", True)
    agrees = agrees and all(entry["same_as_helper"] for entry in others)
    result["agrees"] = bool(agrees) and files.get("status") == "ok"
    if scenario["name"] in NOT_COMPARABLE:
        result["agrees"] = None
        result["not_comparable"] = NOT_COMPARABLE[scenario["name"]]
    return result


def reduce(arguments: argparse.Namespace) -> None:
    record = json.loads(arguments.record.read_text(encoding="utf-8"))
    scenarios = {scenario["name"]: scenario for scenario in record["scenarios"]}
    results = []
    # The SHA-256 of each input that HIEW opened, as the kit measured it before the run.
    inputs: dict[str, str] = {}
    for name in SCENARIOS:
        frames_path = arguments.outputs / f"{name}.frames.json"
        files_path = arguments.outputs / f"{name}.files.json"
        frames = json.loads(frames_path.read_text(encoding="utf-8-sig")) if frames_path.exists() else {}
        files = json.loads(files_path.read_text(encoding="utf-8-sig")) if files_path.exists() else {}
        mode, keys = plan(scenarios[name])
        entry = {"name": name, "module": scenarios[name]["module"], "input": scenarios[name]["input"],
                 "start_mode": mode, "keys": keys}
        entry.update(compare(scenarios[name], record, frames, files, arguments.kit, arguments.outputs))
        results.append(entry)
        if files.get("input_before"):
            inputs.setdefault(scenarios[name]["input"], files["input_before"])
    output = {
        "schema_version": 1,
        "purpose": "HEM reference scenarios replayed in licensed HIEW 8.63 and compared with the hiewbie helper",
        "reproduction": "scripts/hem_hiew_reference.py",
        "helper_record": "docs/evidence/hem/windows-helper-reference.json",
        "helper_source_commit": record["source_commit"],
        "reference": {"product": "HIEW 8.63, registered", "host": arguments.host,
                      "terminal": "ConPTY, 80x25, keys as console input records"},
        "inputs": dict(sorted(inputs.items())),
        "scenarios": results,
    }
    arguments.output.write_text(json.dumps(output, indent=2) + "\n", encoding="utf-8")
    for entry in results:
        texts = sum(text["shown"] for text in entry["texts"]), sum(text["lines"] for text in entry["texts"])
        verdict = {True: "agrees", False: "DIFFERS", None: "n/a"}[entry["agrees"]]
        print(f"{entry['name']:20} {verdict:8} {entry['hiew_status']} "
              f"input={entry['input_after']['same_as_helper']} texts={texts[0]}/{texts[1]} "
              f"offset={entry.get('offset', {}).get('same', '-')} "
              f"written={[(w['name'], w['same_as_helper']) for w in entry.get('written', [])]}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    making = commands.add_parser("kit")
    making.add_argument("--reference-kit", type=Path, required=True)
    making.add_argument("--record", type=Path, required=True)
    making.add_argument("--output", type=Path, required=True)
    making.add_argument("--scenario", action="append", help="only this scenario; repeat for more")
    reducing = commands.add_parser("reduce")
    reducing.add_argument("--kit", type=Path, required=True)
    reducing.add_argument("--outputs", type=Path, required=True)
    reducing.add_argument("--record", type=Path, required=True)
    reducing.add_argument("--output", type=Path, required=True)
    reducing.add_argument("--host", default="")
    arguments = parser.parse_args()
    if arguments.command == "kit":
        make_kit(arguments)
    else:
        reduce(arguments)


if __name__ == "__main__":
    main()
