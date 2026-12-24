#!/usr/bin/env bash
# Bootstrap the pinned compiler in Cloudflare's Ubuntu build image, then use
# the same archive producer as the browser CI workflow.
set -euo pipefail

hiewbie_root="$(cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$hiewbie_root"
hiewbie_cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
export PATH="$hiewbie_cargo_bin:$PATH"

if ! command -v rustup >/dev/null 2>&1; then
    if [[ "$(uname -s)" != "Linux" || "$(uname -m)" != "x86_64" ]]; then
        printf '%s\n' 'Install rustup before building on a host other than Linux x86_64.' >&2
        exit 1
    fi
    hiewbie_rustup_directory="$(mktemp -d)"
    hiewbie_rustup_installer="$hiewbie_rustup_directory/rustup-init"
    trap 'rm -rf -- "$hiewbie_rustup_directory"' EXIT
    # Same audited bootstrap and checksum as build/riscv/Dockerfile.
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
        https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init \
        --output "$hiewbie_rustup_installer"
    printf '%s  %s\n' 20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c \
        "$hiewbie_rustup_installer" | sha256sum --check
    chmod u+x "$hiewbie_rustup_installer"
    "$hiewbie_rustup_installer" -y --no-modify-path --profile minimal --default-toolchain none
fi

hiewbie_toolchain="$(python3 -c 'import pathlib,tomllib; print(tomllib.loads(pathlib.Path("rust-toolchain.toml").read_text())["toolchain"]["channel"])')"
rustup toolchain install "$hiewbie_toolchain" --profile minimal \
    --target wasm32-unknown-unknown --component rustfmt --component clippy
export RUSTUP_TOOLCHAIN="$hiewbie_toolchain"
python3 scripts/build_web.py --legacy-hem
npm ci --prefix docs/site --ignore-scripts
ASTRO_TELEMETRY_DISABLED=1 npm run build --prefix docs/site
# The documentation of each release is built from its tag.
git fetch --depth 1 origin 'refs/tags/v*:refs/tags/v*'
rm -rf dist/documentation
node docs/site/scripts/versions.mjs dist/documentation
python3 scripts/build_online.py
