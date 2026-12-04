#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-inline.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
inline="tests/golden/synthetic/inline"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

for dpr in 1 2; do
  docker run --rm --platform linux/amd64 -v "$root:/work" -w /work "$image" \
    node tools/oracle/inline-parity.mjs "$inline/cases.json" "$inline/chrome-d$dpr.json" "$dpr" | tee "$stage/inline-d$dpr.log"
done
echo "$id" > "$stage/image-id"
