#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
image="${1:-sosie-ref:verify}"
if [ $# -eq 0 ]; then
  docker build --platform linux/amd64 -t "$image" tools/oracle/ref
fi
tools/fetch-goldens.sh >/dev/null

id="$(docker image inspect "$image" --format '{{.Id}}')"
out="target/verify/${id#sha256:}/$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$out"

host_arch="$(uname -m)"
case "$host_arch" in
  x86_64 | amd64) mode=native ;;
  *) mode=emulated ;;
esac

status=0
docker run --rm --platform linux/amd64 -v "$root:/work:ro" -v "$root/$out:/work/$out" -w /work \
  -e GOLDENS_DIR=target/goldens -e SOSIE_IMAGE_ID="$id" -e SOSIE_HOST="$(uname -n)" -e SOSIE_HOST_ARCH="$host_arch" -e SOSIE_CONTAINER="$mode" \
  -e OWNER="$(id -u):$(id -g)" "$image" sh -c 'node tools/oracle/ref/verify.mjs "$0"; s=$?; chown -R "$OWNER" "$0"; exit $s' "$out" || status=$?
echo "$out/verify.json"
exit "$status"
