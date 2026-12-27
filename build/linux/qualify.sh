#!/usr/bin/env bash
# Build the GNU archive with the Jammy sysroot and exercise it under a Jammy kernel.
# Set HIEWBIE_QEMU_ACCEL=kvm to boot the guest on the host CPU instead of TCG.
set -euo pipefail

if [[ $# != 3 || ! $1 =~ ^[a-f0-9]{40}$ ]]; then
    echo "Usage: bash build/linux/qualify.sh <source-commit> <new-output-parent> <target>" >&2
    exit 2
fi
commit=$1
target=$3
case "$target" in
    x86_64-unknown-linux-gnu)
        arch=amd64
        linker=gcc
        qemu=(qemu-system-x86_64 -machine q35)
        emulated_cpu=max
        console=ttyS0
        base_digest=242cd8898b33ea806ef5f13b1076ed7c76f9f989d18384452f7166692438ff1a
        ;;
    aarch64-unknown-linux-gnu)
        arch=arm64
        linker=aarch64-linux-gnu-gcc
        qemu=(qemu-system-aarch64 -machine virt)
        emulated_cpu=cortex-a72
        console=ttyAMA0
        base_digest=075d4abd2817a5023ab0a82f5cb314c5ec0aa64a9c0b40fd3154ca3bfdae979f
        export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$linker"
        ;;
    *)
        echo "Unsupported Jammy release target: $target" >&2
        exit 2
        ;;
esac
# KVM runs the guest on the host CPU; it needs a guest of the host's architecture.
accel=${HIEWBIE_QEMU_ACCEL:-tcg}
case "$accel" in
    tcg)
        qemu+=(-accel tcg -cpu "$emulated_cpu")
        ;;
    kvm)
        if [[ $(uname -m) != "${target%%-*}" || ! -w /dev/kvm ]]; then
            echo "KVM needs a $target host with a writable /dev/kvm." >&2
            exit 2
        fi
        qemu+=(-accel kvm -cpu host)
        ;;
    *)
        echo "HIEWBIE_QEMU_ACCEL must be tcg or kvm." >&2
        exit 2
        ;;
esac
out=$(realpath -m "$2/$target")
mkdir -p -- "$(dirname -- "$out")"
mkdir -- "$out"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
root=$PWD
if [[ -e .git && ( $(git rev-parse HEAD) != "$commit" || -n $(git status --porcelain) ) ]]; then
    echo "Qualify a clean checkout of the requested commit." >&2
    exit 2
fi
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
guest="$work/guest"
mkdir -p "$guest/probe" "$work/"{download,kernel,archives/partial}
chmod 0755 "$work" "$work/download" "$work/archives"
chown _apt "$work/download" "$work/archives/partial"
export LANG=C.UTF-8 CARGO_INCREMENTAL=0 HIEWBIE_BUILDER_IMAGE
: "${HIEWBIE_BUILDER_IMAGE:?Use the Jammy builder image or supply its recorded identity}"
kernel_package=linux-image-unsigned-5.15.0-203-generic

(
    cd "$work/download"
    base="ubuntu-base-22.04.5-base-$arch.tar.gz"
    curl --fail --location --retry 3 --silent --show-error \
        "https://cdimage.ubuntu.com/ubuntu-base/releases/22.04/release/$base" -o "$base"
    printf '%s  %s\n' "$base_digest" "$base" | sha256sum --check
    sha256sum "$base" > "$out/guest-inputs.sha256"
    tar -xzf "$base" -C "$guest"

    apt-get download "$kernel_package:$arch=5.15.0-203.213"
    sha256sum ./*.deb >> "$out/guest-inputs.sha256"
    dpkg-deb -x ./*.deb "$work/kernel"
    dpkg-deb -f ./*.deb Package Version Architecture > "$out/kernel-package.txt"
    apt-get install -y --download-only --no-install-recommends \
        -o "Dir::State::status=$guest/var/lib/dpkg/status" \
        -o "Dir::Cache::archives=$work/archives" \
        -o "APT::Architecture=$arch" \
        "busybox-static:$arch" "python3.10:$arch" "libgcc-s1:$arch"
    cd "$work/archives"
    for package in ./*.deb; do
        sha256sum "$package" >> "$out/guest-inputs.sha256"
        # Keep Ubuntu Base's relative /lib and /bin usrmerge links.
        dpkg-deb --fsys-tarfile "$package" |
            tar --keep-directory-symlink -xf - -C "$guest"
    done
)

dpkg-query -W -f='${binary:Package}=${Version}\n' | LC_ALL=C sort > "$out/builder-packages.txt"
(
    cd /var/lib/apt/lists
    sha256sum -- *_InRelease > "$out/apt-release-indexes.sha256"
)
rustc --version --verbose > "$out/rustc.txt"
"$linker" --version > "$out/linker.txt"
"${qemu[0]}" --version > "$out/qemu.txt"
printf '%s\n' "$accel" > "$out/accel.txt"

cargo fetch --locked
export CARGO_NET_OFFLINE=true
# The program names its commit.
export HIEWBIE_COMMIT=$commit
cargo xtask build --target "$target" 2>&1 | tee "$out/build.log"
binary="${CARGO_TARGET_DIR:-$root/target}/$target/release/hiewbie"
helper="${CARGO_TARGET_DIR:-$root/target}/$target/release/hiewbie-hem-portable-host"
inspect_args=(--target "$target" --artifact "$binary" --commit "$commit")
package_args=("${inspect_args[@]}" --helper "$helper")
readelf -W -h -l -d -V "$binary" > "$out/readelf.txt"
cargo xtask inspect "${inspect_args[@]}" > "$out/inspection.json"
python3 build/linux/evidence.py inspected "$out"

version=$(cargo metadata --no-deps --locked --format-version 1 |
    python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "hiewbie"))')
archive="$out/hiewbie-$version-$target.tar.gz"
cargo xtask package "${package_args[@]}" --evidence "$out/inspected.json" --archive "$archive" |
    tee "$out/package.log"
package_dir=${archive##*/}
package_dir=${package_dir%.tar.gz}
tar -xzf "$archive" -C "$guest/probe" --strip-components=1 --no-same-owner \
    "$package_dir/hiewbie" "$package_dir/hiewbie-hem-portable-host"
test -x "$guest/probe/hiewbie"
test -x "$guest/probe/hiewbie-hem-portable-host"
install -m 755 build/linux/init "$guest/init"
python3 build/host_inspection.py "$guest/probe/host-inspection"
install -m 644 scripts/{linux_guest_smoke,pty_smoke,patch_verify,terminal_screen,hxe}.py "$guest/probe/"
mkdir "$guest/probe/extensions"
install -m 644 examples/plugins/*/*.hxe "$guest/probe/extensions/"
install -m 644 build/extension-check.{sh,txt} "$guest/probe/"
digest=$(sha256sum "$binary")
printf '%s %s %s\n' "$version" "${digest%% *}" "$commit" > "$guest/probe/identity"
(
    cd "$guest"
    find . -print0 | cpio --null -o -H newc --quiet | gzip -1 > "$work/initrd.gz"
)
kernel="$work/kernel/boot/vmlinuz-5.15.0-203-generic"
if [[ "$arch" == arm64 ]]; then
    gzip -dc "$kernel" > "$work/Image"
    kernel="$work/Image"
fi
timeout 240 "${qemu[@]}" -m 768 -smp 2 \
    -kernel "$kernel" -initrd "$work/initrd.gz" \
    -append "console=$console rdinit=/init loglevel=3 panic=5" \
    -monitor none -serial stdio -display none -nic none -no-reboot 2>&1 |
    tee "$out/runtime.log"

python3 build/linux/evidence.py runtime-verified "$out"
cargo xtask validate-evidence "${inspect_args[@]}" --evidence "$out/runtime-verified.json"
cargo xtask verify-package "${package_args[@]}" --evidence "$out/runtime-verified.json" --archive "$archive" |
    tee "$out/verification.json"
(
    cd "$out"
    sha256sum "${archive##*/}" > SHA256SUMS
)
