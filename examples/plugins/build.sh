#!/bin/sh
# Rebuild the example plugins and package their embedded metadata into HXE.
# Usage: examples/plugins/build.sh [--check]
# With --check, compare complete artifacts and verify the example inventory.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
check=false
case ${1-} in
    '') ;;
    --check) check=true ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

target_dir=${CARGO_TARGET_DIR:-$root/target}/example-plugins
mkdir -p "$target_dir/packages"
for manifest in "$root"/examples/plugins/*/Cargo.toml; do
    directory=$(dirname "$manifest")
    plugin=$(basename "$directory")
    (cd "$root" && cargo build --quiet --locked --release \
        --manifest-path "$directory/Cargo.toml" \
        --target wasm32-unknown-unknown --target-dir "$target_dir")
    crate=$(printf 'hiewbie_example_%s' "$plugin" | tr '-' '_')
    built="$target_dir/wasm32-unknown-unknown/release/$crate.wasm"
    packaged="$target_dir/packages/$plugin.hxe"
    (cd "$root" && cargo xtask extension pack \
        --manifest "$directory/$plugin.manifest" --module "$built" --output "$packaged")
    if $check; then
        cmp "$packaged" "$directory/$plugin.hxe"
    else
        cp "$packaged" "$directory/$plugin.hxe"
    fi
done

for source in "$root"/examples/key-maps/*.manifest; do
    name=$(basename "$source" .manifest)
    packaged="$target_dir/packages/$name.hxe"
    (cd "$root" && cargo xtask extension pack --manifest "$source" --output "$packaged")
    if $check; then
        cmp "$packaged" "${source%.manifest}.hxe"
    else
        cp "$packaged" "${source%.manifest}.hxe"
    fi
done

if $check; then
    python3 "$root/scripts/check_plugin_examples.py"
fi
