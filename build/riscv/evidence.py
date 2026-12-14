"""Convert captured build outputs and the QEMU guest result into xtask evidence."""

import hashlib
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from release_evidence import build_evidence, runtime_evidence, write_evidence


def inspected(out: Path) -> dict:
    packages = (out / "builder-packages.txt").read_bytes()
    toolchain = [
        line for line in packages.decode().splitlines()
        if line.startswith(("libc6-riscv64-cross=", "libc6-dev-riscv64-cross=",
                            "linux-libc-dev-riscv64-cross=", "libgcc-s1-riscv64-cross=",
                            "libgcc-13-dev-riscv64-cross="))
    ]
    if len(toolchain) != 5:
        raise SystemExit("RISC-V sysroot package inventory is incomplete")
    return build_evidence(out, {
        "linker": (out / "linker.txt").read_text().splitlines()[0],
        "binutils": (out / "binutils.txt").read_text().splitlines()[0],
        "sysroot": "; ".join(toolchain),
        "builder_image": os.environ["HIEWBIE_BUILDER_IMAGE"],
        "builder_snapshot": os.environ["HIEWBIE_BUILDER_SNAPSHOT"],
        "builder_package_inventory_sha256": hashlib.sha256(packages).hexdigest(),
    }, ["decode.x86-32", "extensions.hem"])


if __name__ == "__main__":
    phase, path = sys.argv[1:]
    out = Path(path)
    if phase not in {"inspected", "runtime-verified"}:
        raise SystemExit(f"unknown evidence phase: {phase}")
    evidence = inspected(out) if phase == "inspected" else runtime_evidence(
        out, "linux", "full-system TCG virt/riscv64, Ubuntu Base 24.04.5"
    )
    write_evidence(out, phase, evidence)
