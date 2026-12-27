#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

failed=""
run() {
  echo "\$ $*"
  "$@" || failed="$failed
  $*"
}

run tools/check-forbid-unsafe.sh
run node tools/golden-stamp.mjs --check
run node tools/oracle/gen-rules.mjs --check
run node tools/check-docs.mjs
run node --test tools/golden-stamp.test.mjs tools/check-docs.test.mjs tools/gallery.test.mjs \
  tools/oracle/moved.test.mjs tools/oracle/media.test.mjs tools/oracle/same-capture.test.mjs

if [ -n "$failed" ]; then
  echo "failed:$failed" >&2
  exit 1
fi
