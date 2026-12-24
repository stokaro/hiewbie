#!/bin/sh
# Build the NES plugin and pack it into nes-cartridge.hxe.
# Usage: plugins/nes-cartridge/build.sh [--check]
# With --check, compare the package with the checked-in file.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
pack_mode=--force
case ${1-} in
    '') ;;
    --check) pack_mode=--check ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

guest=plugins/nes-cartridge
target=wasm32-unknown-unknown
target_dir=${CARGO_TARGET_DIR:-$root/target}/nes-cartridge
cd "$root"
# rustc writes the paths of the shared crates and, with the rust-src component,
# of the standard library into the messages of the module. Make the first ones
# relative, and give the library the path that it has without the component, so
# that every computer builds the same bytes.
sources=$(rustc --print sysroot)/lib/rustlib/src/rust
commit=$(rustc -vV | sed -n 's/^commit-hash: //p')
RUSTFLAGS="--remap-path-prefix=$sources=/rustc/$commit --remap-path-prefix=$root/=" cargo build --quiet --locked --release \
    --manifest-path "$guest/Cargo.toml" --target "$target" --target-dir "$target_dir"
cargo xtask extension pack --manifest "$guest/nes-cartridge.manifest" \
    --module "$target_dir/$target/release/hiewbie_nes_cartridge.wasm" \
    --output "$guest/nes-cartridge.hxe" "$pack_mode"
