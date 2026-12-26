#!/usr/bin/env bash
# Build the Rust server and the WebAssembly frontends into dist/.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release -p shotcoach-server
bash scripts/build-web.sh
echo "bin: target/release/shotcoach"
