#!/usr/bin/env bash
set -euo pipefail

target=$1
archive=$(realpath "$2")
out=$(realpath -m "$3")
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
source build/freebsd/inputs.sh
freebsd_select "$target"
mkdir -p "$out" target
work=$(mktemp -d "$PWD/target/freebsd-hem.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

freebsd_inputs "$out" "$work"
freebsd_linker "$target" "$work"
cargo build --locked --target "$target" -p hiewbie-hem-rebuild-probe
mkdir "$work/media"
install -m 755 "${CARGO_TARGET_DIR:-target}/$target/debug/hiewbie-hem-rebuild-probe" "$work/media/probe"
python3 experiments/hem-rebuild/replay.py --allow-native-execution \
    --cc "$work/freebsd-clang" --build-only "$work/media" "$archive" > "$out/build.json"
genisoimage -quiet -R -o "$work/media.iso" "$work/media"
if ! python3 experiments/hem-rebuild/freebsd_replay.py "$guest" "$work" "$out"; then
    tail -70 "$out/guest.log"
    exit 1
fi
cat "$out/report.json"
