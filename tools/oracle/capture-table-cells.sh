#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
image="${1:?usage: capture-table-cells.sh <reference image>}"
tools/oracle/ref/passed.sh "$image" >/dev/null
docker run --rm --platform linux/amd64 -v "$root:/work" -w /work -e OWNER="$(id -u):$(id -g)" "$image" \
  sh -c 'node tools/oracle/table-cells.mjs; s=$?; chown "$OWNER" tests/fixtures/github/table-cells.json; exit $s'
