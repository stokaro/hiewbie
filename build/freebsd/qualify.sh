#!/usr/bin/env bash
# Cross-link the editor on Linux and run the exact package in an offline FreeBSD guest.
set -euo pipefail

if [[ $# != 3 || ! $2 =~ ^[a-f0-9]{40}$ ]]; then
    echo "Usage: bash build/freebsd/qualify.sh <target> <source-commit> <new-output-directory>" >&2
    exit 2
fi
target=$1
commit=$2
out=$(realpath -m "$3")
# shellcheck source=build/freebsd/inputs.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/inputs.sh"
freebsd_select "$target" || exit 2
mkdir "$out"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
root=$PWD
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export LANG=C.UTF-8 CARGO_INCREMENTAL=0
built_binary="${CARGO_TARGET_DIR:-$root/target}/$target/release/hiewbie"
dpkg-query -W -f='${binary:Package}=${Version}\n' | LC_ALL=C sort > "$out/builder-packages.txt"
rustc --version --verbose > "$out/rustc.txt"
clang-18 --version > "$out/linker.txt"
ld.lld-18 --version > "$out/lld.txt"
"$emulator" --version > "$out/qemu.txt"
# KVM runs the x64 guest on the host CPU. run_guest.py refuses it for ARM64.
accel=${HIEWBIE_QEMU_ACCEL:-tcg}
if [[ $accel == kvm && ( $(uname -m) != x86_64 || ! -w /dev/kvm ) ]]; then
    echo "KVM needs an x86_64 host with a writable /dev/kvm." >&2
    exit 2
fi
printf '%s\n' "$accel" > "$out/accel.txt"

mkdir "$work/guest"
freebsd_inputs "$out" "$work"
freebsd_linker "$target" "$work"

cargo fetch --locked
export CARGO_NET_OFFLINE=true
# The program names its commit.
export HIEWBIE_COMMIT=$commit
cargo xtask build --target "$target" 2>&1 | tee "$out/build.log"
built_helper="${CARGO_TARGET_DIR:-$root/target}/$target/release/hiewbie-hem-portable-host"
# Integration-test builds may relink the release binary in Cargo's target
# directory. Freeze the exact editor and helper before collecting evidence so
# later fixture builds cannot invalidate the inspected package identity.
release="$work/release"
mkdir "$release"
install -m 755 "$built_binary" "$release/hiewbie"
install -m 755 "$built_helper" "$release/hiewbie-hem-portable-host"
binary="$release/hiewbie"
helper="$release/hiewbie-hem-portable-host"
version=$(cargo metadata --no-deps --locked --format-version 1 |
    python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "hiewbie"))')
archive="$out/hiewbie-$version-$target.tar.gz"
inspect_args=(--target "$target" --artifact "$binary" --commit "$commit")
package_args=("${inspect_args[@]}" --helper "$helper")
readelf -W -h -l -d -V "$binary" > "$out/readelf.txt"
grep -F 'Requesting program interpreter: /libexec/ld-elf.so.1]' "$out/readelf.txt"
cargo xtask inspect "${inspect_args[@]}" > "$out/inspection.json"
python3 build/freebsd/evidence.py inspected "$out"

# Build normal fixture binaries for the target and select their Cargo artifact paths.
tests=(--locked --release --target "$target" --no-run --message-format=json)
cargo test "${tests[@]}" -p hiewbie-core --lib > "$work/core.json" 2> "$out/core-build.log"
cargo test "${tests[@]}" -p hiewbie-core --test native_encoding > "$work/encoding.json" 2> "$out/encoding-build.log"
cargo test "${tests[@]}" -p hiewbie-core --test native_encoding_consumers > "$work/encoding-consumers.json" 2> "$out/encoding-consumers-build.log"
cargo test "${tests[@]}" -p hiewbie --test persistence > "$work/persistence.json" 2> "$out/persistence-build.log"
cargo test "${tests[@]}" -p hiewbie --lib > "$work/editor.json" 2> "$out/editor-build.log"
cargo test "${tests[@]}" -p hiewbie-unix-publish --lib > "$work/publish.json" 2> "$out/publish-build.log"
for suite in core encoding encoding-consumers persistence editor publish; do
    test_executable=$(python3 - "$work/$suite.json" <<'PY'
import json
import sys
with open(sys.argv[1]) as events:
    artifacts = (json.loads(line) for line in events)
    (executable,) = [
        artifact["executable"] for artifact in artifacts
        if artifact["reason"] == "compiler-artifact"
        and artifact["profile"]["test"] and artifact["executable"]
    ]
print(executable)
PY
    )
    install -m 755 "$test_executable" "$work/guest/$suite-tests"
done

cargo xtask package "${package_args[@]}" --evidence "$out/inspected.json" --archive "$archive" |
    tee "$out/package.log"
install -m 644 "$archive" "$work/guest/release.tar.gz"
install -m 644 build/freebsd/guest.sh "$work/guest/guest.sh"
python3 build/host_inspection.py "$work/guest/host-inspection"
mkdir "$work/guest/extensions"
install -m 644 examples/plugins/*/*.hxe "$work/guest/extensions/"
install -m 644 build/extension-check.{sh,txt} "$work/guest/"
install -m 644 tests/fixtures/archives/tools.zip "$work/guest/"
digest=$(sha256sum "$binary")
printf '%s %s %s %s\n' "$version" "${digest%% *}" "${target%%-*}" "${commit:0:10}" > "$work/guest/identity"
genisoimage -quiet -R -V HIEWBIE -o "$work/media.iso" "$work/guest"
printf 'Booting the verified FreeBSD %s guest\n' "$guest"
if ! python3 build/freebsd/run_guest.py "$guest" "$work/freebsd.raw" "$work/media.iso" "$out/runtime.log"; then
    tail -70 "$out/runtime.log"
    exit 1
fi
grep -aE '^HIEWBIE_RUNTIME_JSON=|^test result:|^Portable encoding golden corpus passed:|^Persistence (control|suite)|^Publication ' "$out/runtime.log"

python3 build/freebsd/evidence.py runtime-verified "$out"
cargo xtask validate-evidence "${inspect_args[@]}" --evidence "$out/runtime-verified.json"
cargo xtask verify-package "${package_args[@]}" --evidence "$out/runtime-verified.json" \
    --archive "$archive" | tee "$out/verification.json"
(cd "$out" && sha256sum "${archive##*/}" > SHA256SUMS)
