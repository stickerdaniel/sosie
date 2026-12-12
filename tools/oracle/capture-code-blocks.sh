#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-code-blocks.sh <reference image>}"
tools/oracle/ref/passed.sh "$image" >/dev/null
docker run --rm --platform linux/amd64 -v "$root:/work" -w /work -e OWNER="$(id -u):$(id -g)" "$image" \
  sh -c 'node tools/oracle/code-blocks.mjs; s=$?; chown "$OWNER" tests/fixtures/github/code-blocks.json; exit $s'
