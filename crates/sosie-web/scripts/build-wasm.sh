#!/usr/bin/env bash
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: crates/sosie-web/scripts/build-wasm.sh <out-dir>" >&2
  exit 2
fi
mkdir -p "$1"
out="$(cd "$1" && pwd)"
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"

version="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print }' Cargo.lock)"
if [ -z "$version" ]; then
  echo "Cargo.lock names no wasm-bindgen version" >&2
  exit 1
fi
cli="$root/target/wasm-bindgen-cli/$version"
if [ ! -x "$cli/bin/wasm-bindgen" ]; then
  cargo install wasm-bindgen-cli --version "$version" --locked --root "$cli"
fi

rustup target add wasm32-unknown-unknown
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-C target-feature=+simd128" \
  cargo build --release --locked -p sosie-web --target wasm32-unknown-unknown
"$cli/bin/wasm-bindgen" --target web --out-dir "$out" target/wasm32-unknown-unknown/release/sosie_web.wasm
echo "$out/sosie_web_bg.wasm: $(wc -c < "$out/sosie_web_bg.wasm" | tr -d ' ') bytes"
