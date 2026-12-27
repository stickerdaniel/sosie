#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-pages.sh <reference image> [out-dir]}"
out="${2:-target/pages}"
id="$(docker image inspect "$image" --format '{{.Id}}')"
passed="$(tools/oracle/ref/passed.sh "$image")"
mkdir -p "$out"
docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work:ro" -v "$root/$out:/work/$out" -w /work "$image" \
  node tools/oracle/pages.mjs "$out" "$out/github-web.json"
cp "$passed" "$out/verify.json"
echo "$id" > "$out/image-id"
