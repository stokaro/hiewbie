"""Build and runtime evidence shared by the native Unix release qualifiers."""

import json
from pathlib import Path
import re


def build_evidence(out: Path, inputs: dict, capabilities: list[str]) -> dict:
    inspection = json.loads((out / "inspection.json").read_text())
    compiler = dict(
        line.split(": ", 1) for line in (out / "rustc.txt").read_text().splitlines() if ": " in line
    )
    identity = inspection["identity"]
    return {
        "schema_version": 1,
        "identity": identity,
        "state": "inspected",
        "build": {
            "identity": identity,
            "compiler": compiler["release"],
            "command": ["cargo", "xtask", "build", "--target", identity["target"]],
            "inputs": {
                "rustc": f'{compiler["release"]} ({compiler["commit-hash"]}) {compiler["host"]}',
                **inputs,
            },
            "compiled_capabilities": capabilities,
            "log_ref": "build.log",
            "passed": True,
        },
        "inspection": inspection,
        "runtime": None,
    }


def runtime_evidence(out: Path, system: str, description: str) -> dict:
    evidence = json.loads((out / "inspected.json").read_text())
    logs = (out / "runtime.log").read_text(errors="replace")
    markers = re.findall(r"^HIEWBIE_RUNTIME_JSON=(.+)$", logs, flags=re.M)
    if len(markers) != 1:
        raise SystemExit("QEMU guest did not emit exactly one successful runtime result")
    result = json.loads(markers[0])
    if result["sha256"] != evidence["identity"]["sha256"]:
        raise SystemExit("guest and inspection report disagree on the executable digest")
    qemu = (out / "qemu.txt").read_text().splitlines()[0]
    evidence["state"] = "runtime-verified"
    evidence["runtime"] = {
        "identity": evidence["identity"],
        "baseline_id": evidence["inspection"]["baseline_id"],
        "environment": {
            "class": "emulated",
            "system": system,
            "machine": result["machine"],
            "versions": result["versions"],
            "features": result["features"],
            "description": f"{qemu}, {description}",
        },
        "checks": result["checks"],
        "verified_capabilities": result["verified_capabilities"],
        "minimum_runtime_tested": True,
        "log_ref": "runtime.log",
        "passed": True,
    }
    return evidence


def write_evidence(out: Path, phase: str, evidence: dict) -> None:
    (out / f"{phase}.json").write_text(json.dumps(evidence, indent=2) + "\n")
