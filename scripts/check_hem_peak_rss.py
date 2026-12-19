#!/usr/bin/env python3
"""Check the peak resident memory of portable HEM runs.

Guest memory is zero-filled on demand, so a large guest costs host memory only
for the pages a module touches. This check runs one module headless under
explicit resource settings, so it does not depend on the built-in defaults:

- `budget`: the guest is exactly its allocation budget, and the image loads
  below it, relocated if it prefers a higher base.
- `preferred`: the same budget with a larger address space, so the guest grows
  to hold the image at its preferred base.
- `large`: a 1 GiB budget and address space, the largest supported guest.

Each run's peak resident set (the helper's and hiewbie's, whichever is larger)
must stay within `--margin-mib` of the `budget` run and below `--limit-mib`.
Before demand-zero backing, the `large` run alone touched 1 GiB.
"""

from __future__ import annotations

import argparse
import json
import os
import resource
import subprocess
import sys
import tempfile
from pathlib import Path

MIB = 1 << 20
CASES = (
    ("budget", 64 * MIB, 64 * MIB),
    ("preferred", 64 * MIB, 1024 * MIB),
    ("large", 1024 * MIB, 1024 * MIB),
)


def image_base(module: bytes) -> tuple[int, int]:
    """ImageBase and SizeOfImage of a PE32 image."""
    header = int.from_bytes(module[0x3C:0x40], "little")
    optional = header + 24
    if module[:2] != b"MZ" or module[header:header + 4] != b"PE\0\0":
        raise ValueError("the module is not a PE image")
    if int.from_bytes(module[optional:optional + 2], "little") != 0x10B:
        raise ValueError("the module is not PE32")
    base = int.from_bytes(module[optional + 28:optional + 32], "little")
    size = int.from_bytes(module[optional + 56:optional + 60], "little")
    return base, size


def peak_rss_bytes(usage: resource.struct_rusage) -> int:
    # macOS reports bytes; Linux and FreeBSD report KiB.
    return usage.ru_maxrss if sys.platform == "darwin" else usage.ru_maxrss * 1024


def run(command: list[str], environment: dict[str, str], work: Path) -> tuple[dict, int]:
    stdout = work / "stdout.json"
    stderr = work / "stderr.txt"
    with stdout.open("wb") as out, stderr.open("wb") as err:
        child = subprocess.Popen(command, cwd=work, env=environment, stdout=out, stderr=err)
        # wait4 reports this child alone, including the helper it waited for.
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
    if child.returncode != 0:
        raise SystemExit(
            f"{command[0]} exited {child.returncode}: {stderr.read_text(errors='replace')}"
        )
    return json.loads(stdout.read_text(encoding="utf-8")), peak_rss_bytes(usage)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--hiewbie", type=Path, required=True)
    parser.add_argument("--host", type=Path, required=True, help="hiewbie-hem-portable-host")
    parser.add_argument("--module", type=Path, required=True,
                        help="a module whose preferred base is at or above 64 MiB")
    parser.add_argument("--limit-mib", type=int, default=256)
    parser.add_argument("--margin-mib", type=int, default=64)
    parser.add_argument("module_arguments", nargs=argparse.REMAINDER,
                        help="after --: options for --run-hem, before the input file")
    arguments = parser.parse_args()
    extra = arguments.module_arguments
    if extra[:1] == ["--"]:
        extra = extra[1:]

    module = arguments.module.resolve()
    base, size = image_base(module.read_bytes())
    if base < 64 * MIB or base + size > 1024 * MIB:
        raise SystemExit(f"{module.name} prefers {base:08X}; it must load between 64 MiB and 1 GiB")
    peaks: dict[str, int] = {}
    with tempfile.TemporaryDirectory(prefix="hem-peak-rss-") as temporary:
        root = Path(temporary)
        for name, memory_bytes, address_space_bytes in CASES:
            work = root / name
            config = work / "xdg" / "hiewbie"
            config.mkdir(parents=True)
            (config / "settings.json").write_text(json.dumps({
                "version": 1,
                "active": "classic",
                "profiles": {},
                "hem": {"portable": {
                    "memory_bytes": memory_bytes,
                    "address_space_bytes": address_space_bytes,
                }},
            }), encoding="utf-8")
            data = work / "data.bin"
            data.write_bytes(bytes(range(256)))
            environment = os.environ.copy()
            environment.update({
                "HOME": str(work),
                "XDG_CONFIG_HOME": str(work / "xdg"),
                "HIEWBIE_HEM_HOST": str(arguments.host.resolve()),
            })
            environment.pop("HIEWBIE_HEM_QUALIFICATION_TRACE", None)
            command = [str(arguments.hiewbie.resolve()), "--run-hem", str(module), "--json",
                       *extra, str(data)]
            report, peak = run(command, environment, work)
            resources = report.get("portable_resources") or {}
            if (resources.get("memory_bytes"), resources.get("address_space_bytes")) != (
                    memory_bytes, address_space_bytes):
                raise SystemExit(f"{name}: the run used {resources}, not the settings")
            loaded = int(report["module"].get("load_address", "0"), 16)
            at_base = loaded == base
            if name == "budget":
                if loaded == 0 or loaded + size > memory_bytes:
                    raise SystemExit(f"{name}: the image loaded at {loaded:08X}, not below the budget")
            elif not at_base:
                raise SystemExit(f"{name}: the image loaded at {loaded:08X}, not at {base:08X}")
            peaks[name] = peak
            print(f"{name}: guest budget {memory_bytes // MIB} MiB, address space "
                  f"{address_space_bytes // MIB} MiB, image at {loaded:08X}, "
                  f"peak RSS {peak / MIB:.1f} MiB")
    baseline = peaks["budget"]
    problems = [
        f"{name}: peak RSS {peak / MIB:.1f} MiB exceeds "
        f"{min(arguments.limit_mib * MIB, baseline + arguments.margin_mib * MIB) / MIB:.1f} MiB"
        for name, peak in peaks.items()
        if peak > arguments.limit_mib * MIB or peak > baseline + arguments.margin_mib * MIB
    ]
    if problems:
        raise SystemExit("\n".join(problems))


if __name__ == "__main__":
    main()
