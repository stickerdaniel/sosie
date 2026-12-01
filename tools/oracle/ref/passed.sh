#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: passed.sh <reference image>}"
id="$(docker image inspect "$image" --format '{{.Id}}')"
host="$(uname -n)"
record="$(grep -l '"ok": true' target/verify/"${id#sha256:}"/*/verify.json 2>/dev/null | xargs -r grep -l "\"host\": \"$host\"" | tail -1 || true)"
if [ -z "$record" ]; then
  echo "no passing tools/oracle/ref/verify.sh record for $id on $host; run it first" >&2
  exit 1
fi
echo "$record"
