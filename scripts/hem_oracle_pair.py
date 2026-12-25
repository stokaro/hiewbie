#!/usr/bin/env python3
"""Run one HEM scenario in licensed HIEW 8.63 and hiewbie, then diff it.

The operator supplies private HIEW and INI paths at runtime. Raw frames and a
temporary derived INI stay in an automatically removed directory. The retained
report contains generated-input hashes, changed bytes, and sanitized semantic
lines only; it never contains the private paths, configuration values, HIEW
binary identity, license material, or raw screen captures.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import hem_hiew_reference as reference
import hem_windows_reference as fixtures

ROOT = Path(__file__).resolve().parents[1]
HELPER_RECORD = ROOT / "docs/evidence/hem/windows-helper-reference.json"
DRIVER = ROOT / "scripts/hem_oracle_pair.ps1"
PROBE = ROOT / "scripts/hiew_reference_probe.ps1"
CONPTY = ROOT / "scripts/run_conpty.ps1"
SCENARIOS = (
    "pe-entry",
    "pe-entry-declined",
    "xor",
    "xor-cancel",
    "hashes",
    "copyas",
    "sample1",
    "sample3-sum",
    "sample3-end",
    "hem-catalog",
    "share-locked-edit",
    "share-released-edit",
)
EDITOR_SCENARIOS = {
    "share-locked-edit": {
        "input": "pe.exe",
        "mode": "Code",
        "actions": ["F3"],
        # HIEW waits in its Sharing violation prompt; abort it after capture.
        "hiew_tail": ["A"],
        "input_lock": True,
    },
    "share-released-edit": {
        "input": "pe.exe",
        "mode": "Code",
        "actions": ["F3", "Escape"],
        "input_lock": False,
    },
}
CATALOG_SCENARIOS = {
    "hem-catalog": {
        "source": "pe-entry",
        "mode": "Code",
        "actions": ["F11", "F6", "Escape", "F9", "F10", "Escape"],
    }
}
INPUTS = {"data.bin": bytes(range(256)), "pe.exe": fixtures.pe_input()}
# A clean editor exit is not evidence that a module reached its requested action.
# Require a visible result specific to each replay. The remaining unlocked edit
# case needs an explicit edit-mode marker before it can be qualified.
REACH_TOKENS = {
    "pe-entry": ("pe-entry-confirmation",),
    "pe-entry-declined": ("pe-entry-confirmation",),
    "xor": ("exchange-0-title-visible",),
    "xor-cancel": ("exchange-0-title-visible",),
    "hashes": tuple(f"exchange-0-line-{index}-visible" for index in range(4)),
    "copyas": ("exchange-0-line-0-visible",),
    "sample1": ("exchange-12-line-0-visible",),
    "sample3-sum": ("exchange-1-line-0-visible",),
    "sample3-end": ("exchange-0-line-0-visible",),
    "hem-catalog": ("registered-module-version-visible", "registered-module-description-visible"),
    "share-locked-edit": ("sharing-violation-modal",),
}
BOX = str.maketrans({character: " " for character in "─│┌┐└┘├┤┬┴┼═║╔╗╚╝╠╣╦╩╬▲▼◆►◄"})
WINDOWS_PATH = re.compile(r"(?i)\b[A-Z]:\\(?:[^\s|]+\\)*[^\s|]*")
UNIX_PATH = re.compile(r"(?<!\w)/(?:[^\s|/]+/)+[^\s|]*")


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


@contextmanager
def private_scratch():
    # Windows can hold a just-exited copied executable open briefly. Retry
    # removal so a complete, matching oracle report does not fail on cleanup.
    path = Path(tempfile.mkdtemp(prefix="hiewbie-hem-pair-"))
    try:
        yield path
    finally:
        for attempt in range(20):
            try:
                shutil.rmtree(path)
                break
            except PermissionError:
                if attempt == 19:
                    raise
                time.sleep(0.25)


def scenario_map() -> dict[str, dict]:
    record = json.loads(HELPER_RECORD.read_text(encoding="utf-8"))
    return {entry["name"]: entry for entry in record["scenarios"]}


def module_name(scenario: dict) -> str:
    return Path(scenario["report"]["module"]["path"].replace("\\", "/")).name


def find_module(directory: Path, name: str) -> Path:
    matches = [path for path in directory.rglob("*") if path.is_file() and path.name.casefold() == name.casefold()]
    if len(matches) != 1:
        raise ValueError(f"expected exactly one public module named {name}, found {len(matches)}")
    return matches[0]


def exchange_reference(scenario: dict) -> list[dict]:
    result = []
    for exchange in (scenario.get("report") or {}).get("exchanges", []):
        result.append(
            {
                "service": exchange["service"],
                "title": sanitize_line(str(exchange.get("title", "")), []),
                "text": [sanitize_line(str(line), []) for line in exchange.get("text", [])],
                "answer": exchange.get("answer"),
            }
        )
    return result


def prepare(root: Path, modules: Path, selected: list[str]) -> Path:
    known = scenario_map()
    unknown = [name for name in selected if name not in SCENARIOS]
    if unknown:
        raise ValueError(f"unsupported paired scenario: {', '.join(unknown)}")
    (root / "inputs").mkdir(parents=True)
    (root / "modules").mkdir()
    for name, data in INPUTS.items():
        (root / "inputs" / name).write_bytes(data)
    rows = []
    for name in selected:
        if name in EDITOR_SCENARIOS:
            rows.append(
                {
                    "name": name,
                    "module": None,
                    "module_sha256": None,
                    "input": EDITOR_SCENARIOS[name]["input"],
                    "mode": EDITOR_SCENARIOS[name]["mode"],
                    "actions": EDITOR_SCENARIOS[name]["actions"],
                    "hiew_tail": EDITOR_SCENARIOS[name].get("hiew_tail", []),
                    "candidate_tail": [],
                    "input_lock": EDITOR_SCENARIOS[name]["input_lock"],
                    "public_exchange_reference": [],
                }
            )
            continue
        source = known[CATALOG_SCENARIOS.get(name, {}).get("source", name)]
        module = module_name(source)
        public = find_module(modules, module)
        expected = source["report"]["module"]["sha256"]
        if sha256(public.read_bytes()) != expected:
            raise ValueError(f"public module {module} does not match the recorded scenario")
        folder = root / "modules" / name
        folder.mkdir()
        shutil.copyfile(public, folder / module)
        companion = public.with_suffix(".ini")
        if companion.is_file():
            shutil.copyfile(companion, folder / companion.name)
        if name in CATALOG_SCENARIOS:
            mode = CATALOG_SCENARIOS[name]["mode"]
            actions = CATALOG_SCENARIOS[name]["actions"]
        else:
            mode, actions = reference.plan(source)
        metadata = source["report"]["module"]
        rows.append(
            {
                "name": name,
                "module": module,
                "module_sha256": expected,
                "input": source["input"],
                "mode": mode,
                "actions": actions,
                # F11 opens hiewbie's combined catalog. Its two bundled
                # commands precede the sole HEM row in this isolated folder.
                "candidate_navigation": ["Down", "Down"],
                "candidate_tail": ["F5", "F9"] if name in ("pe-entry", "xor") else [],
                "input_lock": False,
                "registered_module": {
                    "name": metadata["name"],
                    "short_name": metadata["short_name"],
                    "version": metadata["version"],
                    "description": metadata.get("about", []),
                },
                "public_exchange_reference": []
                if name in CATALOG_SCENARIOS
                else exchange_reference(source),
            }
        )
    plan = root / "plan.json"
    plan.write_text(json.dumps({"schema_version": 1, "scenarios": rows}, indent=2) + "\n", encoding="utf-8")
    return plan


def sanitize_line(line: str, private_roots: list[str]) -> str:
    for root in private_roots:
        if root:
            line = re.sub(re.escape(root), "<PRIVATE>", line, flags=re.IGNORECASE)
    line = WINDOWS_PATH.sub("<PATH>", line)
    line = UNIX_PATH.sub("<PATH>", line)
    return " ".join(line.translate(BOX).split())


def semantic_tokens(
    screen: str,
    registered_module: dict | None = None,
    public_exchanges: list[dict] | None = None,
) -> list[str]:
    """Classify visible behavior without retaining proprietary screen text."""
    lowered = screen.casefold()
    tokens = []
    checks = (
        ("legacy-hem-catalog", "hiew external modules"),
        ("hiewbie-extension-catalog", "extensions"),
        ("pe-entry-confirmation", "do set entrypoint here"),
        ("legacy-yes-no-controls", "[y/n]"),
        ("hiewbie-enter-escape-controls", "enter | esc"),
        ("hiewbie-proposed-edit-review", "proposed edit"),
        ("metadata-loading-dialog", "inspecting executable metadata"),
        ("save-recovery-warning", "review the save with hiewbie --recovery"),
        ("sharing-violation-modal", "sharing violation"),
        ("legacy-retry-abort-controls", "(r)etry or (a)bort"),
        ("xor-module-dialog", "xor"),
    )
    for token, text in checks:
        if text in lowered:
            tokens.append(token)
    # The review names the key in the function bar. The hint line of earlier
    # builds stays recognized for recorded pairs.
    if "f5 apply the edit" in lowered or ("proposed edit" in lowered and "5apply" in lowered):
        tokens.append("hiewbie-apply-control")
    if "hiew 8.63" in lowered or "hiewbie 0." in lowered:
        tokens.append("editor-view")
    if "hiew external modules" in lowered:
        if "6info" in lowered:
            tokens.append("legacy-hem-info-control")
        if "9unload" in lowered:
            tokens.append("legacy-hem-unload-control")
        if "10load" in lowered:
            tokens.append("legacy-hem-load-control")
    if "extensions" in lowered:
        # The function bar of HIEW's window since F11-03..05; the hint line
        # of earlier builds stays recognized for recorded pairs.
        if "6info" in lowered:
            tokens.append("hiewbie-hem-info-control")
        if "f2 load" in lowered or "10load" in lowered:
            tokens.append("hiewbie-hem-load-control")
        if "f5 rescan" in lowered or "4rescan" in lowered:
            tokens.append("hiewbie-hem-rescan-control")
        if "f8 unload" in lowered or "9unload" in lowered:
            tokens.append("hiewbie-hem-unload-control")
    if registered_module:
        if any(
            str(registered_module.get(field, "")).casefold() in lowered
            for field in ("name", "short_name")
            if registered_module.get(field)
        ):
            tokens.append("registered-module-title-visible")
        version = str(registered_module.get("version", ""))
        if version and version.casefold() in lowered:
            tokens.append("registered-module-version-visible")
        descriptions = [
            str(line).strip(" =*-")
            for line in registered_module.get("description", [])
            if str(line).strip(" =*-")
        ]
        if descriptions and any(line.casefold() in lowered for line in descriptions):
            tokens.append("registered-module-description-visible")
    normalized = sanitize_line(screen, []).casefold()
    for exchange_index, exchange in enumerate(public_exchanges or []):
        title = str(exchange.get("title", "")).casefold()
        if title and title in normalized:
            tokens.append(f"exchange-{exchange_index}-title-visible")
        for line_index, line in enumerate(exchange.get("text", [])):
            line = str(line).casefold()
            if line and line in normalized:
                tokens.append(f"exchange-{exchange_index}-line-{line_index}-visible")
    return tokens


def transcript(
    frames: dict,
    private_roots: list[str],
    registered_module: dict | None = None,
    public_exchanges: list[dict] | None = None,
) -> list[dict]:
    result = []
    for frame in frames.get("frames", []):
        screen = frame.get("screen", "")
        result.append(
            {
                "action": frame.get("action"),
                "cursor": frame.get("cursor"),
                "geometry": [frame.get("columns"), frame.get("rows")],
                "tokens": semantic_tokens(screen, registered_module, public_exchanges),
                "appearance_token": sha256(
                    (frame.get("attributes_base64", "") + "\0" + screen).encode("utf-8")
                ),
            }
        )
    return result


def frame_diff(hiew: dict, candidate: dict) -> dict:
    hiew_tokens = hiew.get("tokens", [])
    candidate_tokens = candidate.get("tokens", [])
    if hiew_tokens == candidate_tokens:
        kind = "exact" if hiew.get("appearance_token") == candidate.get("appearance_token") else "geometry-theme-only"
    else:
        kind = "semantic"
    return {
        "action": hiew.get("action") or candidate.get("action"),
        "kind": kind,
        "hiew_only": [token for token in hiew_tokens if token not in candidate_tokens],
        "hiewbie_only": [token for token in candidate_tokens if token not in hiew_tokens],
        "cursor_equal": hiew.get("cursor") == candidate.get("cursor"),
    }


def side_report(
    source: dict,
    private_roots: list[str],
    registered_module: dict | None,
    public_exchanges: list[dict] | None,
) -> tuple[dict, list[dict]]:
    frames = transcript(
        source.get("frames", {}), private_roots, registered_module, public_exchanges
    )
    report = {
        "status": sanitize_line(str(source.get("status", "missing")), private_roots),
        "input_before": source.get("input_before"),
        "input_after": source.get("input_after"),
        "size_after": source.get("size_after"),
        "changed": source.get("changed", []),
        "recovery_artifacts": source.get("recovery_artifacts", []),
        "input_lock": source.get("input_lock", False),
        "exit_code": source.get("exit_code"),
        "forced_termination": source.get("forced_termination", False),
        "frames": [{key: value for key, value in frame.items() if key != "appearance_token"} for frame in frames],
    }
    return report, frames


def reached_requested_state(plan: dict, report: dict, frames: list[dict]) -> bool | None:
    markers = REACH_TOKENS.get(plan["name"])
    if markers is not None:
        seen = {token for frame in frames for token in frame["tokens"]}
        return all(marker in seen for marker in markers)
    # The fake CI case has no private module. A byte change proves that its
    # synthetic action ran; equal unchanged bytes cannot prove a no-op action.
    if plan["name"] == "fake-pe-entry" and report["changed"]:
        return True
    return None


def compare_pair(plan: dict, raw: dict, private_roots: list[str] | None = None) -> dict:
    private_roots = private_roots or []
    sides = {}
    transcripts = {}
    for side in ("hiew", "hiewbie"):
        sides[side], transcripts[side] = side_report(
            raw[side],
            private_roots,
            plan.get("registered_module"),
            plan.get("public_exchange_reference"),
        )
    hiew_frames = transcripts["hiew"]
    hiew_tail = plan.get("hiew_tail", [])
    if hiew_tail:
        if [frame["action"] for frame in hiew_frames[-len(hiew_tail):]] != hiew_tail:
            raise ValueError("missing HIEW dialog completion action")
        hiew_frames = hiew_frames[:-len(hiew_tail)]
    candidate_frames = transcripts["hiewbie"]
    navigation = plan.get("candidate_navigation", [])
    if navigation:
        aligned = []
        index = 0
        while index < len(candidate_frames):
            frame = candidate_frames[index]
            aligned.append(frame)
            index += 1
            if frame["action"] == "F11":
                for action in navigation:
                    if index >= len(candidate_frames) or candidate_frames[index]["action"] != action:
                        raise ValueError(f"missing hiewbie catalog navigation action {action}")
                    index += 1
        candidate_frames = aligned
    diffs = []
    for index in range(max(len(hiew_frames), len(candidate_frames))):
        diffs.append(
            frame_diff(
                hiew_frames[index] if index < len(hiew_frames) else {},
                candidate_frames[index] if index < len(candidate_frames) else {},
            )
        )
    byte_equal = (
        sides["hiew"]["input_after"] == sides["hiewbie"]["input_after"]
        and sides["hiew"]["size_after"] == sides["hiewbie"]["size_after"]
        and sides["hiew"]["changed"] == sides["hiewbie"]["changed"]
    )
    process_succeeded = {
        side: (
            report["status"] == "ok"
            and report["exit_code"] == 0
            and not report["forced_termination"]
            and bool(report["frames"])
        )
        for side, report in sides.items()
    }
    reached = {
        side: reached_requested_state(plan, report, transcripts[side])
        for side, report in sides.items()
    }
    execution_succeeded = {
        side: process_succeeded[side] and reached[side] is True
        for side in sides
    }
    return {
        "name": plan["name"],
        "module": plan.get("module"),
        "registered_module": plan.get("registered_module"),
        "public_exchange_reference": plan.get("public_exchange_reference", []),
        "input": plan["input"],
        "execution_oracle": {
            "equal": all(execution_succeeded.values()),
            "mandatory": True,
            "sides": execution_succeeded,
            "process_succeeded": process_succeeded,
            "reached_requested_state": reached,
        },
        "byte_oracle": {"equal": byte_equal, "mandatory": True},
        "semantic_summary": {
            "exact_frames": sum(diff["kind"] == "exact" for diff in diffs),
            "geometry_theme_only_frames": sum(diff["kind"] == "geometry-theme-only" for diff in diffs),
            "semantic_difference_frames": sum(diff["kind"] == "semantic" for diff in diffs),
            "first_divergent_step": next((index for index, diff in enumerate(diffs) if diff["kind"] == "semantic"), None),
        },
        "frame_diffs": diffs,
        "sides": sides,
    }


def load_side(output: Path, name: str, side: str) -> dict:
    summary = json.loads((output / f"{name}.{side}.json").read_text(encoding="utf-8-sig"))
    frames = json.loads((output / f"{name}.{side}.frames.json").read_text(encoding="utf-8-sig"))
    summary["frames"] = frames
    summary["exit_code"] = frames.get("exit_code")
    summary["forced_termination"] = frames.get("forced_termination", False)
    return summary


def privacy() -> dict:
    return {
        "raw_screens_retained": False,
        "private_paths_retained": False,
        "configuration_values_retained": False,
        "hiew_identity_retained": False,
        "license_material_retained": False,
    }


def reduce(plan_path: Path, raw_output: Path, retained: Path, private_roots: list[str] | None = None) -> dict:
    plan = json.loads(plan_path.read_text(encoding="utf-8"))
    scenarios = []
    for row in plan["scenarios"]:
        scenarios.append(
            compare_pair(
                row,
                {side: load_side(raw_output, row["name"], side) for side in ("hiew", "hiewbie")},
                private_roots,
            )
        )
    report = {
        "schema_version": 2,
        "purpose": "Paired semantic HEM replay in licensed HIEW 8.63 and hiewbie",
        "privacy": privacy(),
        "scenarios": scenarios,
    }
    retained.parent.mkdir(parents=True, exist_ok=True)
    retained.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def retain_failure(
    plan_path: Path,
    raw_output: Path,
    retained: Path,
    diagnostic: str,
    private_roots: list[str],
) -> dict:
    plan = json.loads(plan_path.read_text(encoding="utf-8"))
    scenarios = []
    for row in plan["scenarios"]:
        available = {}
        errors = {}
        for side in ("hiew", "hiewbie"):
            try:
                available[side] = load_side(raw_output, row["name"], side)
            except (OSError, ValueError, json.JSONDecodeError) as error:
                errors[side] = sanitize_line(str(error), private_roots)
        if len(available) == 2:
            entry = compare_pair(row, available, private_roots)
            entry["incomplete"] = True
        else:
            entry = {
                "name": row["name"],
                "module": row.get("module"),
                "registered_module": row.get("registered_module"),
                "public_exchange_reference": row.get("public_exchange_reference", []),
                "input": row["input"],
                "incomplete": True,
                "sides": {
                    side: side_report(
                        source,
                        private_roots,
                        row.get("registered_module"),
                        row.get("public_exchange_reference"),
                    )[0]
                    for side, source in available.items()
                },
                "missing_side_diagnostics": errors,
            }
        scenarios.append(entry)
    report = {
        "schema_version": 2,
        "purpose": "Interrupted paired semantic HEM replay in licensed HIEW 8.63 and hiewbie",
        "privacy": privacy(),
        "failure": {"diagnostic": diagnostic},
        "scenarios": scenarios,
    }
    retained.parent.mkdir(parents=True, exist_ok=True)
    retained.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def run(arguments: argparse.Namespace) -> None:
    if os.name != "nt":
        raise SystemExit("paired HIEW execution requires an interactive Windows desktop")
    for path, label in ((arguments.hiew, "HIEW"), (arguments.hiew_config, "HIEW INI"), (arguments.hiewbie, "hiewbie")):
        if not path.is_file():
            raise SystemExit(f"{label} path is not a file")
    selected = arguments.scenario or ["pe-entry"]
    with private_scratch() as private:
        plan = prepare(private, arguments.modules, selected)
        raw_output = private / "raw"
        command = [
            "powershell.exe",
            "-NoLogo",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            str(DRIVER),
            "-Hiew",
            str(arguments.hiew),
            "-HiewConfig",
            str(arguments.hiew_config),
            "-Hiewbie",
            str(arguments.hiewbie),
            "-Plan",
            str(plan),
            "-Out",
            str(raw_output),
        ]
        if arguments.candidate_host:
            command += ["-CandidateHost", str(arguments.candidate_host)]
        completed = subprocess.run(command, capture_output=True, text=True)
        if completed.returncode:
            diagnostic = sanitize_line(
                " ".join(part for part in (completed.stdout, completed.stderr) if part).strip(),
                [str(private), str(arguments.hiew.parent), str(arguments.hiew_config.parent)],
            )
            retain_failure(
                plan,
                raw_output,
                arguments.output,
                diagnostic or "no diagnostic",
                [str(private), str(arguments.hiew.parent), str(arguments.hiew_config.parent)],
            )
            raise ValueError(f"Windows pair driver failed: {diagnostic or 'no diagnostic'}")
        report = reduce(
            plan,
            raw_output,
            arguments.output,
            [str(private), str(arguments.hiew.parent), str(arguments.hiew_config.parent)],
        )
    failed = [
        entry["name"]
        for entry in report["scenarios"]
        if not entry["execution_oracle"]["equal"]
        or not entry["byte_oracle"]["equal"]
    ]
    for entry in report["scenarios"]:
        summary = entry["semantic_summary"]
        print(
            f"{entry['name']}: execution={'ok' if entry['execution_oracle']['equal'] else 'FAILED'}; "
            f"bytes={'equal' if entry['byte_oracle']['equal'] else 'DIFFER'}; "
            f"semantic differences={summary['semantic_difference_frames']}"
        )
    if failed:
        raise SystemExit(f"paired oracle failed: {', '.join(failed)}")


def fake(arguments: argparse.Namespace) -> None:
    before = sha256(b"before")
    after = sha256(b"after")
    plan = {"name": "fake-pe-entry", "module": "Fake.hem", "input": "pe.exe"}
    common = {
        "status": "ok",
        "input_before": before,
        "input_after": after,
        "size_after": 5,
        "changed": [{"offset": "A0", "before": "E2", "after": "00"}],
        "recovery_artifacts": [],
        "exit_code": 0,
        "forced_termination": False,
    }
    def frames(line: str) -> dict:
        return {"frames": [{"action": "Enter", "columns": 80, "rows": 25, "cursor": [0, 0],
                             "screen": line, "attributes_base64": "AA=="}]}
    pair = compare_pair(
        plan,
        {
            "hiew": {**common, "frames": frames("Do set entrypoint here ? [y/n]")},
            "hiewbie": {**common, "frames": frames("Do set entrypoint here ? Enter | Esc")},
        },
    )
    report = {"schema_version": 2, "fixture": True, "scenarios": [pair]}
    arguments.output.parent.mkdir(parents=True, exist_ok=True)
    arguments.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if (
        not pair["execution_oracle"]["equal"]
        or not pair["byte_oracle"]["equal"]
        or pair["semantic_summary"]["semantic_difference_frames"] != 1
    ):
        raise SystemExit("fake paired oracle did not detect the expected semantic-only difference")
    print("PASS: fake paired oracle kept equal bytes and one semantic UI difference")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    running = commands.add_parser("run")
    running.add_argument("--hiew", type=Path, required=True)
    running.add_argument("--hiew-config", type=Path, required=True)
    running.add_argument("--hiewbie", type=Path, required=True)
    running.add_argument("--candidate-host", type=Path, help="portable HEM child to force for hiewbie")
    running.add_argument("--modules", type=Path, required=True)
    running.add_argument("--scenario", action="append", choices=SCENARIOS)
    running.add_argument("--output", type=Path, required=True)
    fixture = commands.add_parser("fake")
    fixture.add_argument("--output", type=Path, required=True)
    arguments = parser.parse_args()
    try:
        if arguments.command == "run":
            run(arguments)
        else:
            fake(arguments)
    except (OSError, ValueError, json.JSONDecodeError) as error:
        raise SystemExit(f"paired oracle: {error}") from error


if __name__ == "__main__":
    main()
