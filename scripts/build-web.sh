#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

expected="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/[version = "]/, ""); print; exit}' Cargo.lock)"
actual="$(wasm-bindgen --version | awk '{print $2}')"
if [ "$expected" != "$actual" ]; then
  echo "wasm-bindgen CLI $actual does not match Cargo.lock version $expected" >&2
  exit 1
fi

cargo build --release --locked --target wasm32-unknown-unknown -p wordapp --lib
mkdir -p dist
wasm-bindgen --target web --no-typescript \
  --out-dir dist --out-name wordlattice \
  target/wasm32-unknown-unknown/release/wordapp.wasm
cp -R web/. dist/
echo "Web bundle written to dist/"
