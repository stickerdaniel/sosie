#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-file-page.sh <reference image>}"
out="tests/fixtures/github/file-page.json"
tools/oracle/ref/passed.sh "$image" >/dev/null
docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" \
  node tools/oracle/file-page.mjs "$out"
