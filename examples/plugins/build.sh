#!/bin/sh
# Rebuild the example analysis plugins and refresh their manifest hashes.
# Usage: examples/plugins/build.sh [--check]
# With --check, fail if a rebuilt module differs from the checked-in one.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
check=false
case ${1-} in
    '') ;;
    --check) check=true ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

target_dir=${CARGO_TARGET_DIR:-$root/target}/example-plugins
for manifest in "$root"/examples/plugins/*/Cargo.toml; do
    directory=$(dirname "$manifest")
    plugin=$(basename "$directory")
    (cd "$root" && cargo build --quiet --locked --release \
        --manifest-path "$directory/Cargo.toml" \
        --target wasm32-unknown-unknown --target-dir "$target_dir")
    crate=$(printf 'hiewbie_example_%s' "$plugin" | tr '-' '_')
    built="$target_dir/wasm32-unknown-unknown/release/$crate.wasm"
    if $check; then
        cmp "$built" "$directory/$plugin.wasm"
        continue
    fi
    cp "$built" "$directory/$plugin.wasm"
    digest=$(shasum -a 256 "$directory/$plugin.wasm" 2>/dev/null || sha256sum "$directory/$plugin.wasm")
    digest=${digest%% *}
    sed "s/^sha256=.*/sha256=$digest/" "$directory/$plugin.hxe" > "$directory/$plugin.hxe.new"
    mv "$directory/$plugin.hxe.new" "$directory/$plugin.hxe"
done

if $check; then
    python3 "$root/scripts/check_plugin_examples.py"
fi
