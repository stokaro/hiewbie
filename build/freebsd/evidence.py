"""Record the FreeBSD builder, release sysroot, and isolated guest run."""

import hashlib
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_evidence import build_evidence, runtime_evidence, write_evidence


def inspected(out: Path) -> dict:
    checksums = (out / "freebsd-inputs.sha256").read_text().splitlines()
    return build_evidence(out, {
        "linker": (out / "linker.txt").read_text().splitlines()[0],
        "lld": (out / "lld.txt").read_text().strip(),
        "sysroot": f"FreeBSD 14.5-RELEASE {checksums[0].split()[1]} SHA-256 {checksums[0].split()[0]}",
        "guest_image_sha256": checksums[1].split()[0],
        "builder_image": os.environ["HIEWBIE_BUILDER_IMAGE"],
        "builder_snapshot": os.environ["HIEWBIE_BUILDER_SNAPSHOT"],
        "builder_package_inventory_sha256": hashlib.sha256(
            (out / "builder-packages.txt").read_bytes()
        ).hexdigest(),
    }, ["decode.aarch64", "decode.x86-32", "extensions.hem"])


if __name__ == "__main__":
    phase, path = sys.argv[1:]
    out = Path(path)
    if phase not in {"inspected", "runtime-verified"}:
        raise SystemExit(f"unknown evidence phase: {phase}")
    evidence = inspected(out) if phase == "inspected" else runtime_evidence(
        out, "freebsd", "full-system TCG, FreeBSD 14.5-RELEASE official BASIC-CI"
    )
    write_evidence(out, phase, evidence)
