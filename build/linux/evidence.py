"""Convert Jammy build and QEMU guest results into native package evidence."""

import hashlib
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_evidence import build_evidence, runtime_evidence, write_evidence


def inspected(out: Path) -> dict:
    packages = (out / "builder-packages.txt").read_bytes()
    cross = out.name.startswith("aarch64-")
    names = (
        ("libc6-arm64-cross", "libc6-dev-arm64-cross", "linux-libc-dev-arm64-cross")
        if cross
        else ("libc6", "libc6-dev", "linux-libc-dev")
    )
    sysroot = [
        line
        for line in packages.decode().splitlines()
        if line.split("=", 1)[0].split(":")[0] in names
    ]
    if len(sysroot) != len(names):
        raise SystemExit("Jammy sysroot package inventory is incomplete")
    return build_evidence(out, {
        "linker": (out / "linker.txt").read_text().splitlines()[0],
        "sysroot": "; ".join(sysroot),
        "builder_image": os.environ["HIEWBIE_BUILDER_IMAGE"],
        "builder_package_inventory_sha256": hashlib.sha256(packages).hexdigest(),
        "apt_release_index_inventory_sha256": hashlib.sha256(
            (out / "apt-release-indexes.sha256").read_bytes()
        ).hexdigest(),
        "guest_input_inventory_sha256": hashlib.sha256(
            (out / "guest-inputs.sha256").read_bytes()
        ).hexdigest(),
    }, ["decode.x86-32", "extensions.hem"])


if __name__ == "__main__":
    phase, path = sys.argv[1:]
    out = Path(path)
    if phase == "inspected":
        evidence = inspected(out)
    elif phase == "runtime-verified":
        evidence = runtime_evidence(out, "linux", "full-system TCG, Ubuntu Base 22.04.5")
    else:
        raise SystemExit(f"unknown evidence phase: {phase}")
    write_evidence(out, phase, evidence)
