#!/usr/bin/env bash
# Qualify save durability across simulated power cuts in a FreeBSD 14.5 guest.
# Run as root in the FreeBSD builder image (build/freebsd/Dockerfile) built for
# x86_64-unknown-freebsd.
set -euo pipefail

if [[ $# -lt 1 ]]; then
    echo "Usage: bash build/freebsd/restart.sh <new-output-dir> [--filesystem ufs|zfs]" \
        "[--boundary <name>]... [--accel auto|kvm|tcg] [--renumber]" >&2
    exit 2
fi
out=$(realpath -m "$1")
shift
target=x86_64-unknown-freebsd
# shellcheck source=build/freebsd/inputs.sh
source "$(dirname -- "${BASH_SOURCE[0]}")/inputs.sh"
freebsd_select "$target"
mkdir -p -- "$(dirname -- "$out")"
mkdir -- "$out"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export LANG=C.UTF-8 CARGO_INCREMENTAL=0
rustc --version > "$out/rustc.txt"
freebsd_inputs "$out" "$work"
freebsd_linker "$target" "$work"

tests=$(cargo test --locked --target "$target" --no-run -p hiewbie --lib --message-format=json \
    2> "$out/build.log" | python3 -c '
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if message.get("reason") == "compiler-artifact" and message.get("executable") \
            and message["target"]["kind"] == ["lib"]:
        print(message["executable"])
')
test -x "$tests"
mkdir "$work/media"
install -m 755 "$tests" "$work/media/hiewbie-tests"
install -m 644 build/freebsd/restart-guest.sh "$work/media/restart.sh"
genisoimage -quiet -R -V HIEWBIE -o "$work/media.iso" "$work/media"
python3 build/freebsd/run_restart.py --image "$work/freebsd.raw" --media "$work/media.iso" \
    --out "$out" --work "$work" "$@"
