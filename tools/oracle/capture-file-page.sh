#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-file-page.sh <reference image>}"
out="tests/fixtures/github/file-page.json"
tools/oracle/ref/passed.sh "$image" >/dev/null
docker run --rm --platform linux/amd64 -v "$root:/work" -w /work -e OWNER="$(id -u):$(id -g)" "$image" \
  sh -c 'node tools/oracle/file-page.mjs "$0"; s=$?; chown "$OWNER" "$0"; exit $s' "$out"
