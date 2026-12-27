#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-rows.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
rows="tests/golden/synthetic/rows"
stage="target/oracle"

cd "$root"
image="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
record="$(tools/oracle/ref/passed.sh "$image")"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/text-rows.mjs "$rows/cases.json" "$rows/chrome.json" | tee "$stage/rows.log"
node tools/golden-stamp.mjs --record rows "$record"
