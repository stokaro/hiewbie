#!/bin/sh
# TEST-006 runs in Unix guests with only base utilities. Pass an absolute
# executable path. The fixture directory can be on a read-only volume.
set -eu

binary=$1
fixtures=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" HOME="$work"
cd "$work"
for name in pe32 macho elf64; do
    image="$fixtures/$name.bin"
    before=$(cksum "$image")
    {
        "$binary" --headers "$image"
        "$binary" --structures "$image"
        "$binary" --entry --dump "$image"
    } >>report
    test "$(cksum "$image")" = "$before"
done
diff "$fixtures/host-inspection.txt" report
echo 'TEST-006 passed for PE32 x86, Mach-O arm64 and ELF64 x86-64'
