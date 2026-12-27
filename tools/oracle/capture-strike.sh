#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-strike.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
strike="tests/golden/synthetic/strike"
stage="target/oracle"

cd "$root"
image="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
record="$(tools/oracle/ref/passed.sh "$image")"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/strike-rows.mjs "$strike/cases.json" "$strike/chrome.json" | tee "$stage/strike.log"
node tools/golden-stamp.mjs --record strike "$record"
