#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 2 ]; then
  echo "usage: crates/sosie-web/scripts/build-wasm.sh <out-dir> [features]" >&2
  exit 2
fi
features=()
if [ $# -eq 2 ]; then
  features=(--features "$2")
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
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-C target-feature=+simd128 --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  cargo build --profile wasm --locked -p sosie-web --target wasm32-unknown-unknown ${features[@]+"${features[@]}"}
"$cli/bin/wasm-bindgen" --target web --remove-name-section --out-dir "$out" target/wasm32-unknown-unknown/wasm/sosie_web.wasm
echo "$out/sosie_web_bg.wasm: $(wc -c < "$out/sosie_web_bg.wasm" | tr -d ' ') bytes"
