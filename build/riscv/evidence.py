"""Convert captured build outputs and the QEMU guest result into xtask evidence."""

import hashlib
import json
import os
from pathlib import Path
import re
import sys

TARGET = "riscv64gc-unknown-linux-gnu"
CAPABILITY = "decode.x86-32"


def build_evidence(out: Path) -> dict:
    inspection = json.loads((out / "inspection.json").read_text())
    compiler = dict(
        line.split(": ", 1) for line in (out / "rustc.txt").read_text().splitlines() if ": " in line
    )
    packages = (out / "builder-packages.txt").read_bytes()
    toolchain = [
        line for line in packages.decode().splitlines()
        if line.startswith(("libc6-riscv64-cross=", "libc6-dev-riscv64-cross=",
                            "linux-libc-dev-riscv64-cross=", "libgcc-s1-riscv64-cross=",
                            "libgcc-13-dev-riscv64-cross="))
    ]
    if len(toolchain) != 5:
        raise SystemExit("RISC-V sysroot package inventory is incomplete")
    return {
        "schema_version": 1,
        "identity": inspection["identity"],
        "state": "inspected",
        "build": {
            "identity": inspection["identity"],
            "compiler": compiler["release"],
            "command": ["cargo", "xtask", "build", "--target", TARGET],
            "inputs": {
                "rustc": f'{compiler["release"]} ({compiler["commit-hash"]}) {compiler["host"]}',
                "linker": (out / "linker.txt").read_text().splitlines()[0],
                "binutils": (out / "binutils.txt").read_text().splitlines()[0],
                "sysroot": "; ".join(toolchain),
                "builder_image": os.environ["HIEWBIE_BUILDER_IMAGE"],
                "builder_snapshot": os.environ["HIEWBIE_BUILDER_SNAPSHOT"],
                "builder_package_inventory_sha256": hashlib.sha256(packages).hexdigest(),
            },
            "compiled_capabilities": [CAPABILITY],
            "log_ref": "build.log",
            "passed": True,
        },
        "inspection": inspection,
        "runtime": None,
    }


def runtime_evidence(out: Path) -> dict:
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
            "system": "linux",
            "machine": result["machine"],
            "versions": result["versions"],
            "features": result["features"],
            "description": f"{qemu}, full-system TCG virt/riscv64, Ubuntu Base 24.04.5",
        },
        "checks": result["checks"],
        "verified_capabilities": result["verified_capabilities"],
        "minimum_runtime_tested": True,
        "log_ref": "runtime.log",
        "passed": True,
    }
    return evidence


if __name__ == "__main__":
    phase, path = sys.argv[1:]
    out = Path(path)
    collect = {"inspected": build_evidence, "runtime-verified": runtime_evidence}[phase]
    (out / f"{phase}.json").write_text(json.dumps(collect(out), indent=2) + "\n")
