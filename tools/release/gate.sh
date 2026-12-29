#!/usr/bin/env bash
set -euo pipefail
# shellcheck source=tools/release/lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -eq 2 ] || { echo "usage: tools/release/gate.sh <version> <commit>" >&2; exit 2; }
tag="v$1" commit=$2

view="$(release_view "$tag")"
if [ "$(jq -r .isDraft <<< "$view")" = false ]; then
  echo "release $tag is published, so this run builds nothing" >&2
  echo "published=true"
  exit
fi
tagged="$(tag_commit "$tag")"
[ "${tagged:-$commit}" = "$commit" ] || fail "tag $tag points at $tagged, not $commit"
echo "releasing $tag at $commit" >&2
echo "published=false"
