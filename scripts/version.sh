#!/usr/bin/env bash
# Print the ShotCoach version declared in the workspace Cargo.toml plus git info.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(awk '/^\[workspace\.package\]/{f=1} f && /^version *=/{gsub(/[" ]/,"",$3); print $3; exit}' Cargo.toml)
sha=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)
branch=$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)
dirty=""
if [ -n "$(git status --porcelain 2>/dev/null)" ]; then dirty="-dirty"; fi
echo "ShotCoach v${version} (${sha}${dirty}, ${branch})"
