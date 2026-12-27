#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-khmer-burmese.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/thai-lao-lines.mjs tools/oracle/testdata/khmer-burmese-texts.json crates/sosie-core/tests/khmer-breaks.json | tee "$stage/khmer-burmese.log"
docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/thai-lao-lines.mjs tools/oracle/testdata/burmese-texts.json crates/sosie-core/tests/burmese-breaks.json 0 | tee -a "$stage/khmer-burmese.log"
echo "$id" > "$stage/image-id"
