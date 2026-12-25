#!/usr/bin/env bash
# Get the release tags that the versions of the documentation are built from.
# A full clone keeps its history: --depth would cut it at the newest release.
set -euo pipefail

if [[ "$(git rev-parse --is-shallow-repository)" == true ]]; then
    git fetch --depth 1 origin 'refs/tags/v*:refs/tags/v*'
else
    git fetch origin 'refs/tags/v*:refs/tags/v*'
fi
