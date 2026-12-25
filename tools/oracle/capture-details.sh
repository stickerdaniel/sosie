#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-details.sh <reference image> [fixture]}"
fixture="${2:-tests/fixtures/github/details.json}"
tools/oracle/ref/passed.sh "$image" >/dev/null
docker run --rm --platform linux/amd64 -v "$root:/work" -w /work -e OWNER="$(id -u):$(id -g)" "$image" \
  sh -c 'node tools/oracle/details.mjs "$0"; s=$?; chown "$OWNER" "$0"; exit $s' "$fixture"
