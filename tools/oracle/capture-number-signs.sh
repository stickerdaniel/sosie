#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture-number-signs.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="target/oracle"

cd "$root"
id="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$stage"
tools/oracle/ref/passed.sh "$image" > "$stage/verify-record"

docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/number-signs.mjs crates/sosie-core/tests/number-signs.json | tee "$stage/number-signs.log"
echo "$id" > "$stage/image-id"
