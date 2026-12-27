#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-emoji-cjk.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/emoji-cjk-faces.mjs crates/sosie-core/src/fonts/emoji_cjk.rs crates/sosie-core/tests/emoji-cjk-faces.json | tee "$stage/emoji-cjk.log"
echo "$id" > "$stage/image-id"
