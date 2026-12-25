#!/bin/sh
# Run the tests of the plugins that are not members of the workspace. Each of
# them has its own lockfile. The workspace tests cover the other crates here.
# Usage: plugins/test.sh
set -eu

[ $# -eq 0 ] || { echo "usage: $0" >&2; exit 2; }

cd "$(dirname "$0")/.."
target_dir=${CARGO_TARGET_DIR:-target/example-plugins}
for lockfile in plugins/*/Cargo.lock; do
    plugin=$(dirname "$lockfile")
    echo "Testing $plugin"
    cargo test --quiet --locked --manifest-path "$plugin/Cargo.toml" --target-dir "$target_dir"
done
