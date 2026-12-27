#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-glyph-coverage.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/glyph-coverage.mjs crates/sosie-core/tests/glyph-coverage.json | tee "$stage/glyph-coverage.log"
echo "$id" > "$stage/image-id"
