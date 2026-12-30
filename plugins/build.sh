#!/bin/sh
# Build a plugin and pack it into plugins/NAME/NAME.hxe.
# Usage: plugins/build.sh NAME [--check]
# With --check, compare the package with the checked-in file.
set -eu

usage() {
    echo "usage: $0 NAME [--check]" >&2
    exit 2
}

root=$(cd "$(dirname "$0")/.." && pwd)
name=${1:?"usage: $0 NAME [--check]"}
pack_mode=--force
case ${2-} in
    '') ;;
    --check) pack_mode=--check ;;
    *) usage ;;
esac

guest=plugins/$name
[ -f "$root/$guest/$name.manifest" ] || usage
target=wasm32-unknown-unknown
target_dir=${CARGO_TARGET_DIR:-$root/target}/$name
module=hiewbie_$(printf %s "$name" | tr - _).wasm
cd "$root"
# rustc writes the paths of the shared crates and, with the rust-src component,
# of the standard library into the messages of the module. Make the first ones
# relative, and give the library the path that it has without the component, so
# that every computer builds the same bytes.
sources=$(rustc --print sysroot)/lib/rustlib/src/rust
commit=$(rustc -vV | sed -n 's/^commit-hash: //p')
# The byte 1Fh between the options lets a path contain a space.
flags=$(printf '%s\037%s' "--remap-path-prefix=$sources=/rustc/$commit" "--remap-path-prefix=$root/=")
if [ "$name" = fatbin ]; then
    # This guest links crates from the registry. Never embed a developer's home.
    flags=$(printf '%s\037%s' "$flags" "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src/=/registry/")
fi
RUSTC_WRAPPER=$root/plugins/stable-rustc.sh \
CARGO_ENCODED_RUSTFLAGS=$flags cargo build --quiet --locked --release \
    --manifest-path "$guest/Cargo.toml" --target "$target" --target-dir "$target_dir"
cargo xtask extension pack --manifest "$guest/$name.manifest" \
    --module "$target_dir/$target/release/$module" \
    --output "$guest/$name.hxe" "$pack_mode"
