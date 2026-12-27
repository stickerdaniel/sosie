#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-svg-images.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage" tests/fixtures/svg/chromium
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/svg-images.mjs tests/fixtures/svg tests/fixtures/svg/chromium | tee "$stage/svg-images.log"
echo "$id" > "$stage/image-id"
