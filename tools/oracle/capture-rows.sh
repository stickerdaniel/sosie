#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-rows.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
rows="tests/golden/synthetic/rows"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/text-rows.mjs "$rows/cases.json" "$rows/chrome.json" | tee "$stage/rows.log"
echo "$id" > "$stage/image-id"
