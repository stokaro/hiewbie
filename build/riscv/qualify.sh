#!/usr/bin/env bash
# Build and exercise a release candidate inside the x86_64 builder image.
set -euo pipefail

if [[ $# != 2 || ! $1 =~ ^[a-f0-9]{40}$ ]]; then
    echo "Usage: bash build/riscv/qualify.sh <source-commit> <new-output-directory>" >&2
    exit 2
fi
commit=$1
out=$(realpath -m "$2")
mkdir "$out"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
root=$PWD
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
target=riscv64gc-unknown-linux-gnu
export CARGO_TARGET_RISCV64GC_UNKNOWN_LINUX_GNU_LINKER=riscv64-linux-gnu-gcc
export LANG=C.UTF-8 CARGO_INCREMENTAL=0
binary="${CARGO_TARGET_DIR:-$root/target}/$target/release/hiewbie"
helper="${CARGO_TARGET_DIR:-$root/target}/$target/release/hiewbie-hem-portable-host"

# Record installed host dependencies and pin immutable downloads used by the guest.
dpkg-query -W -f='${binary:Package}=${Version}\n' | LC_ALL=C sort > "$out/builder-packages.txt"
rustc --version --verbose > "$out/rustc.txt"
riscv64-linux-gnu-gcc --version > "$out/linker.txt"
riscv64-linux-gnu-ld --version > "$out/binutils.txt"
qemu-system-riscv64 --version > "$out/qemu.txt"

base=ubuntu-base-24.04.5-base-riscv64.tar.gz
mkdir "$work/downloads" "$work/guest" "$work/kernel"
chmod 0755 "$work"
chown _apt "$work/downloads"
(
    cd "$work/downloads"
    curl --fail --location --retry 3 --silent --show-error \
        "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/$base" -o "$base"
    printf '651c516f291259ec913caa1efd0cfff738cd223adfc6617c884f07af487f08cf  %s\n' "$base" |
        sha256sum --check
    mapfile -t packages < "$root/build/riscv/guest-packages.txt"
    apt-get download "${packages[@]}"
    sha256sum --strict --check "$root/build/riscv/guest-packages.sha256"
    cp "$root/build/riscv/guest-packages.sha256" "$out/guest-inputs.sha256"
    sha256sum "$base" >> "$out/guest-inputs.sha256"
    tar -xzf "$base" -C "$work/guest"
    # Extract with the host tools. The target kernel and Python execute in QEMU.
    for package in ./*_riscv64.deb; do
        case "$package" in
            ./linux-image-*) dpkg-deb -x "$package" "$work/kernel" ;;
            *) dpkg-deb -x "$package" "$work/guest" ;;
        esac
    done
)

cargo fetch --locked
export CARGO_NET_OFFLINE=true
# The program names its commit.
export HIEWBIE_COMMIT=$commit
cargo xtask build --target "$target" 2>&1 | tee "$out/build.log"
version=$(cargo metadata --no-deps --locked --format-version 1 |
    python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "hiewbie"))')
archive="$out/hiewbie-$version-$target.tar.gz"
inspect_args=(--target "$target" --artifact "$binary" --commit "$commit")
package_args=("${inspect_args[@]}" --helper "$helper")
riscv64-linux-gnu-readelf -W -h -l -d -V "$binary" > "$out/readelf.txt"
grep -E 'Machine:[[:space:]]+RISC-V' "$out/readelf.txt"
grep -E 'Flags:.*double-float ABI' "$out/readelf.txt"
grep -F '/lib/ld-linux-riscv64-lp64d.so.1]' "$out/readelf.txt"
cargo xtask inspect "${inspect_args[@]}" > "$out/inspection.json"
python3 build/riscv/evidence.py inspected "$out"

cargo xtask package "${package_args[@]}" --evidence "$out/inspected.json" --archive "$archive" |
    tee "$out/package.log"
mkdir "$work/guest/probe"
package_dir=${archive##*/}
package_dir=${package_dir%.tar.gz}
tar -xzf "$archive" -C "$work/guest/probe" --strip-components=1 --no-same-owner \
    "$package_dir/hiewbie" "$package_dir/hiewbie-hem-portable-host"
test -x "$work/guest/probe/hiewbie"
test -x "$work/guest/probe/hiewbie-hem-portable-host"
install -m 755 build/riscv/init "$work/guest/init"
python3 build/host_inspection.py "$work/guest/probe/host-inspection"
install -m 644 scripts/{linux_guest_smoke,pty_smoke,patch_verify,hxe}.py "$work/guest/probe/"
mkdir "$work/guest/probe/extensions"
install -m 644 examples/plugins/*/*.hxe "$work/guest/probe/extensions/"
install -m 644 build/extension-check.{sh,txt} "$work/guest/probe/"
digest=$(sha256sum "$binary")
printf '%s %s %s\n' "$version" "${digest%% *}" "$commit" > "$work/guest/probe/identity"
(
    cd "$work/guest"
    find . -print0 | cpio --null -o -H newc --quiet | gzip -1 > "$work/initrd.gz"
)
timeout 180 qemu-system-riscv64 \
    -machine virt -cpu rv64 -m 512 -smp 2 -bios default \
    -kernel "$work/kernel/boot/vmlinuz-6.8.0-31-generic" -initrd "$work/initrd.gz" \
    -append 'console=ttyS0 rdinit=/init loglevel=3 panic=5' \
    -monitor none -serial stdio -display none -nic none -no-reboot 2>&1 |
    tee "$out/runtime.log"

python3 build/riscv/evidence.py runtime-verified "$out"
cargo xtask validate-evidence "${inspect_args[@]}" --evidence "$out/runtime-verified.json"
cargo xtask verify-package "${package_args[@]}" --evidence "$out/runtime-verified.json" \
    --archive "$archive" | tee "$out/verification.json"
mkdir "$work/altered"
altered="$work/altered/${archive##*/}"
cp "$archive" "$altered"
printf 'altered' >> "$altered"
if cargo xtask verify-package "${package_args[@]}" --evidence "$out/runtime-verified.json" \
    --archive "$altered" > "$out/altered-package.log" 2>&1; then
    echo "The verifier accepted a modified archive" >&2
    exit 1
fi
grep -F 'archive differs from the inspected executable and locked packaging inputs' "$out/altered-package.log"
(cd "$out" && sha256sum "${archive##*/}" > SHA256SUMS)
