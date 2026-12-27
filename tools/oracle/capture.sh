#!/usr/bin/env bash
set -euo pipefail

image="${1:?usage: capture.sh <reference image>}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
text="tests/golden/synthetic/text"
paint="tests/golden/synthetic/paint"
stage="target/oracle"

cd "$root"
image="$(docker image inspect "$image" --format '{{.Id}}')"
mkdir -p "$text" "$paint" "$stage"
record="$(tools/oracle/ref/passed.sh "$image")"

node tools/oracle/corpus.mjs 20261124 "$text/corpus-1.json"
node tools/oracle/corpus.mjs 777 "$text/corpus-2.json"
node tools/oracle/paint-cases.mjs 4242 "$text/corpus-2.json" "$paint/cases-1.json"
node tools/oracle/paint-cases.mjs 99 "$text/corpus-1.json" "$paint/cases-2.json"

oracle() {
  docker run --rm --user "$(id -u):$(id -g)" --platform linux/amd64 -v "$root:/work" -w /work "$image" node tools/oracle/text-parity.mjs "$@"
}

oracle geometry "$text/corpus-1.json" "$text/chrome-1.json" | tee "$stage/geometry-1.log"
oracle geometry "$text/corpus-2.json" "$text/chrome-2.json" | tee "$stage/geometry-2.log"
for set in 1 2; do
  rm -rf "$stage/paint-$set"
  oracle paint "$paint/cases-$set.json" "$stage/paint-$set" | tee "$stage/paint-$set.log"
  mv "$stage/paint-$set/boxes.json" "$paint/boxes-$set.json"
done
node tools/golden-stamp.mjs --record text,paint "$record"
