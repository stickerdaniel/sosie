#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-inline.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
inline="tests/golden/synthetic/inline"
stage="target/oracle"

cd "$root"
image="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
record="$(tools/oracle/ref/passed.sh "$image")"

for dpr in 1 2; do
  docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
    node tools/oracle/inline-parity.mjs "$inline/cases.json" "$inline/chrome-d$dpr.json" "$dpr" | tee "$stage/inline-d$dpr.log"
done
node tools/golden-stamp.mjs --record inline "$record"
