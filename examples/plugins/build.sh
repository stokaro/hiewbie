#!/bin/sh
# Rebuild the example plugins and the test plugins, and package their embedded
# metadata into HXE.
# Usage: examples/plugins/build.sh [--check]
# With --check, compare complete artifacts, those of plugins/ as well, run the
# tests of plugins/, and verify the example inventory.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
check=false
case ${1-} in
    '') ;;
    --check) check=true ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

target_dir=${CARGO_TARGET_DIR:-$root/target}/example-plugins
pack_mode=--force
if $check; then
    pack_mode=--check
fi
for manifest in "$root"/examples/plugins/*/Cargo.toml "$root"/tests/fixtures/plugins/*/Cargo.toml; do
    directory=$(dirname "$manifest")
    plugin=$(basename "$directory")
    # A plugin can use a crate of this repository, whose path must not change
    # the bytes: see plugins/build.sh. Cargo splits RUSTFLAGS at a space of the
    # path, but not CARGO_ENCODED_RUSTFLAGS.
    (cd "$root" && RUSTC_WRAPPER="$root/plugins/stable-rustc.sh" \
        CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$root/=" cargo build --quiet --locked --release \
        --manifest-path "$directory/Cargo.toml" \
        --target wasm32-unknown-unknown --target-dir "$target_dir")
    crate=$(printf 'hiewbie_example_%s' "$plugin" | tr '-' '_')
    built="$target_dir/wasm32-unknown-unknown/release/$crate.wasm"
    (cd "$root" && cargo xtask extension pack \
        --manifest "$directory/$plugin.manifest" --module "$built" \
        --output "$directory/$plugin.hxe" "$pack_mode")
done

for source in "$root"/examples/key-maps/*.manifest; do
    (cd "$root" && cargo xtask extension pack --manifest "$source" \
        --output "${source%.manifest}.hxe" "$pack_mode")
done

if $check; then
    # CI runs this script, so no package of plugins/ falls behind its sources.
    for manifest in "$root"/plugins/*/*.manifest; do
        sh "$root/plugins/build.sh" "$(basename "$manifest" .manifest)" --check
    done
    # The workspace tests do not include these plugins.
    sh "$root/plugins/test.sh"
    python3 "$root/scripts/check_plugin_examples.py"
fi
