"""Replay a qualified GNU/Linux archive on the runner's own CPU.

A target whose floor kernel cannot boot on its CPU family under hardware
virtualization keeps an emulated minimum-runtime record. This replay runs the
same archive on a hosted runner of the selected release and records how the
runner executed it. The release gate compares it with the candidate archive.

Usage: hardware_replay.py <qualification directory> <new output directory> --runner LABEL
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ("linux_guest_smoke", "pty_smoke", "patch_verify", "terminal_screen", "hxe")
EXECUTABLES = ("hiewbie", "hiewbie-hem-portable-host")


def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            value.update(chunk)
    return value.hexdigest()


def runtime_class(detect=subprocess.run) -> tuple[str, str]:
    """`native` on bare metal, `virtual-machine` under a hypervisor.

    A container or a QEMU guest without KVM does not count as hardware.
    """
    container = detect(["systemd-detect-virt", "--container"], capture_output=True, text=True)
    if container.returncode == 0:
        raise SystemExit(f"Refusing to replay inside a container ({container.stdout.strip()})")
    vm = detect(["systemd-detect-virt", "--vm"], capture_output=True, text=True)
    name = vm.stdout.strip()
    if vm.returncode != 0:
        if name == "none":
            return "native", "bare metal"
        raise SystemExit(f"systemd-detect-virt failed: {vm.stderr.strip() or name}")
    if name == "qemu":
        raise SystemExit("Refusing to replay in a QEMU guest without KVM: that is emulation")
    return "virtual-machine", f"{name} hypervisor"


def extract(archive: Path, stem: str, probe: Path) -> None:
    with tarfile.open(archive, "r:gz") as tar:
        for name in EXECUTABLES:
            member = tar.getmember(f"{stem}/{name}")
            if not member.isfile():
                raise SystemExit(f"{archive.name} holds {name} as something other than a file")
            source = tar.extractfile(member)
            destination = probe / name
            with source, destination.open("wb") as file:
                shutil.copyfileobj(source, file)
            destination.chmod(0o755)


def lay_out_probe(probe: Path) -> None:
    subprocess.run(
        [sys.executable, ROOT / "build/host_inspection.py", probe / "host-inspection"],
        check=True, timeout=30,
    )
    for script in SCRIPTS:
        shutil.copyfile(ROOT / "scripts" / f"{script}.py", probe / f"{script}.py")
    extensions = probe / "extensions"
    extensions.mkdir()
    for module in sorted((ROOT / "examples/plugins").glob("*/*.hxe")):
        shutil.copyfile(module, extensions / module.name)
    for name in ("extension-check.sh", "extension-check.txt"):
        shutil.copyfile(ROOT / "build" / name, probe / name)


def result_of(log: str) -> dict:
    markers = re.findall(r"^HIEWBIE_RUNTIME_JSON=(.+)$", log, flags=re.M)
    if len(markers) != 1:
        raise SystemExit("The replay did not emit exactly one successful runtime result")
    return json.loads(markers[0])


def replay(dist: Path, out: Path, runner: str, detect=subprocess.run) -> dict:
    identity = json.loads((dist / "runtime-verified.json").read_text())["identity"]
    target = identity["target"]
    archives = sorted(dist.glob(f"hiewbie-*-{target}.tar.gz"))
    if len(archives) != 1:
        raise SystemExit(f"Expected one {target} archive in {dist}")
    archive = archives[0]
    stem = archive.name.removesuffix(".tar.gz")
    version = stem.removeprefix("hiewbie-").removesuffix(f"-{target}")
    machine = platform.machine()
    if not target.startswith(f"{machine}-"):
        raise SystemExit(f"A {machine} runner cannot replay {target} on its own CPU")
    runtime, hypervisor = runtime_class(detect)
    archive_digest = digest(archive)
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory(prefix="hiewbie-replay-") as temporary:
        probe = Path(temporary) / "probe"
        probe.mkdir()
        extract(archive, stem, probe)
        lay_out_probe(probe)
        if digest(probe / "hiewbie") != identity["sha256"]:
            raise SystemExit("The archive holds another executable than its evidence")
        completed = subprocess.run(
            [sys.executable, probe / "linux_guest_smoke.py", probe / "hiewbie", version,
             identity["sha256"], identity["source_commit"]],
            capture_output=True, text=True, timeout=600,
        )
    log = completed.stdout + completed.stderr
    (out / "runtime.log").write_text(log)
    print(log, end="", flush=True)
    if completed.returncode != 0:
        raise SystemExit(f"The replay failed with status {completed.returncode}")
    if digest(archive) != archive_digest:
        raise SystemExit("The archive changed during the replay")
    result = result_of(log)
    if result["sha256"] != identity["sha256"] or result["machine"] != machine:
        raise SystemExit("The replay reports another executable or CPU")
    image = " ".join(filter(None, (os.environ.get("ImageOS"), os.environ.get("ImageVersion"))))
    record = {
        "source_commit": identity["source_commit"],
        "target": target,
        "runner": runner,
        "class": runtime,
        "versions": result["versions"],
        "sha256": identity["sha256"],
        "archive_sha256": archive_digest,
        "checks": result["checks"],
        "description": ", ".join(filter(None, (
            f"{runner} runner", image, hypervisor, f"Linux {platform.release()}",
            f"native {machine} process",
        ))),
        "passed": True,
    }
    (out / "hardware-replay.json").write_text(json.dumps(record, indent=2) + "\n")
    return record


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("dist", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--runner", required=True)
    arguments = parser.parse_args()
    replay(arguments.dist, arguments.out, arguments.runner)


if __name__ == "__main__":
    main()
