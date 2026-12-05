#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-reviews.sh <reference image> [out-dir] [set]}"
out="${2:-target/reviews}"
set="${3:-}"
id="$(docker image inspect "$image" --format '{{.Id}}')"
passed="$(tools/oracle/ref/passed.sh "$image")"
mkdir -p "$out"
docker run --rm --platform linux/amd64 -v "$root:/work:ro" -v "$root/$out:/work/$out" -w /work \
  -e GITHUB_TOKEN -e OWNER="$(id -u):$(id -g)" "$image" \
  sh -c 'node tools/oracle/reviews.mjs "$0" "$1"; s=$?; chown -R "$OWNER" "$0"; exit $s' "$out" "$set"
cp "$passed" "$out/verify.json"
echo "$id" > "$out/image-id"
