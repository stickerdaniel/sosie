#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-strike.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
strike="tests/golden/synthetic/strike"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/strike-rows.mjs "$strike/cases.json" "$strike/chrome.json" | tee "$stage/strike.log"
echo "$id" > "$stage/image-id"
