#!/usr/bin/env bash
# Qualify save durability across a simulated power cut in a Jammy guest.
# Run as root in the Linux builder image (build/linux/Dockerfile).
set -euo pipefail

if [[ $# -lt 1 ]]; then
    echo "Usage: bash build/linux/restart.sh <new-output-dir> [--boundary <name>]..." >&2
    exit 2
fi
out=$(realpath -m "$1")
shift
mkdir -p -- "$(dirname -- "$out")"
mkdir -- "$out"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
guest="$work/guest"
mkdir -p "$guest"/{bin,probe,proc,sys,dev,mnt} "$work"/{download,kernel,busybox}
chmod 0755 "$work" "$work/download"
chown _apt "$work/download"
kernel_version=5.15.0-203-generic

(
    cd "$work/download"
    apt-get download "linux-image-unsigned-$kernel_version=5.15.0-203.213" \
        "linux-modules-$kernel_version=5.15.0-203.213" busybox-static
    sha256sum ./*.deb > "$out/guest-inputs.sha256"
    dpkg-deb -x ./linux-image-unsigned-*.deb "$work/kernel"
    dpkg-deb -x ./linux-modules-*.deb "$work/kernel"
    dpkg-deb -x ./busybox-static_*.deb "$work/busybox"
)
# Ubuntu builds the virtio disk driver as a module. Copy it and its
# dependencies, and list them in load order for the guest init.
python3 - "$work/kernel/lib/modules/$kernel_version" "$guest" <<'PYTHON'
import re
import shutil
import sys
from pathlib import Path

modules, guest = Path(sys.argv[1]), Path(sys.argv[2])
# The package has no modules.dep, so read each module's own depends= field.
by_name = {path.stem.replace("-", "_"): path for path in modules.rglob("*.ko")}
order = []

def load(name):
    path = by_name[name]
    found = re.search(rb"(?:^|\0)depends=([^\0]*)\0", path.read_bytes())
    for need in filter(None, (found[1].decode() if found else "").split(",")):
        load(need.replace("-", "_"))
    if path not in order:
        order.append(path)

for name in ("virtio_pci", "virtio_blk"):
    # A driver missing here is built into the kernel.
    if name in by_name:
        load(name)
lines = []
for path in order:
    target = guest / "lib" / "modules" / path.name
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(path, target)
    lines.append(f"/lib/modules/{path.name}\n")
(guest / "probe" / "modules").write_text("".join(lines))
print("guest modules:", " ".join(path.name for path in order))
PYTHON
install -m 755 "$work/busybox/bin/busybox" "$guest/bin/busybox"

tests=$(cargo test --locked --no-run -p hiewbie --lib --message-format=json 2>/dev/null |
    python3 -c '
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if message.get("reason") == "compiler-artifact" and message.get("executable") \
            and message["target"]["kind"] == ["lib"]:
        print(message["executable"])
')
test -x "$tests"
install -m 755 "$tests" "$guest/probe/hiewbie-tests"
# Copy the test binary's glibc runtime from this image into the guest.
ldd "$tests" | grep -o '/[^ ]*' | while read -r library; do
    mkdir -p "$guest$(dirname -- "$library")"
    cp -L -- "$library" "$guest$library"
done
install -m 755 build/linux/restart-init "$guest/init"
(
    cd "$guest"
    find . -print0 | cpio --null -o -H newc --quiet | gzip -1 > "$work/initrd.gz"
)
rustc --version > "$out/rustc.txt"
python3 build/linux/run_restart.py --kernel "$work/kernel/boot/vmlinuz-$kernel_version" \
    --initrd "$work/initrd.gz" --out "$out" --work "$work" "$@"
