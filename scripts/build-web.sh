#!/usr/bin/env bash
# Build the Rust/Leptos frontends to WebAssembly and assemble dist/.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --target wasm32-unknown-unknown -p shotcoach-web-match

rm -rf dist
mkdir -p dist/pkg
cp -r public/. dist/
cp web/match.html web/home.html web/tokens.css web/match.css dist/

wasm-bindgen --target web --no-typescript --out-dir dist/pkg --out-name match \
  target/wasm32-unknown-unknown/release/shotcoach_web_match.wasm

echo "dist/ ready"
